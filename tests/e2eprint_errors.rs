//! CLI coverage for the argument checks of the printer, logical block, dispatch
//! table, hash table and sorting builtins.

#[path = "common/mod.rs"]
mod common;

use std::process::{Command, Stdio};

use common::{CliEvalCase, assert_ncl_eval_cases, run_command_with_stdin, run_ncl};

fn assert_values(expected: &str, forms: &[&str]) {
    let cases = forms
        .iter()
        .map(|form| CliEvalCase::new(*form, *form, expected))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

fn assert_rejected(forms: &[&str]) {
    let cases = forms
        .iter()
        .map(|form| {
            CliEvalCase::new(
                *form,
                format!("(handler-case (progn {form} :accepted) (error () :rejected))"),
                ":REJECTED",
            )
        })
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

#[test]
fn write_to_string_applies_each_printer_keyword() {
    let cases = [
        (
            "(subseq (write-to-string (vector 1) :array nil) 0 2)",
            "\"#<\"",
        ),
        ("(write-to-string '(1) :circle t)", "\"(1)\""),
        ("(write-to-string (make-symbol \"A\") :gensym nil)", "\"A\""),
        ("(write-to-string '((1)) :level 1)", "\"(#)\""),
        ("(write-to-string 5 :radix t)", "\"5.\""),
        ("(write-to-string 1 :readably nil)", "\"1\""),
        ("(write-to-string 1 :pretty nil)", "\"1\""),
        ("(write-to-string '(1) :length nil)", "\"(1)\""),
        (
            "(write-to-string '(1) :length 1180591620717411303424)",
            "\"(1)\"",
        ),
        (
            "(write-to-string '(1) :level 680564733841876926926749214863536422912)",
            "\"(1)\"",
        ),
        ("(write-to-string 5 :base 10 :base 2)", "\"5\""),
        ("(write-to-string 1 'bogus 1 :allow-other-keys t)", "\"1\""),
        ("(write-to-string 1 5 1 :allow-other-keys t)", "\"1\""),
    ]
    .map(|(form, expected)| CliEvalCase::new(form, form, expected));
    assert_ncl_eval_cases(&cases);
}

#[test]
fn readably_printing_an_unreadable_object_signals_print_not_readable() {
    assert_values(
        "T",
        &["(handler-case (write-to-string #'car :readably t) \
             (print-not-readable (c) (eq (print-not-readable-object c) #'car)))"],
    );
}

#[test]
fn a_print_error_the_runtime_discards_does_not_surface_in_a_later_error() {
    let mut repl = Command::new(env!("CARGO_BIN_EXE_ncl"));
    repl.stdin(Stdio::piped()).stdout(Stdio::piped());
    let output = run_command_with_stdin(
        &mut repl,
        b"#'car\n(handler-case (write-to-string 1 :bogus 1) \
          (print-not-readable () :stale) (error () :later-error))\n",
    );
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().last(), Some(":LATER-ERROR"), "{stdout}");
}

#[test]
fn write_to_string_signals_cycles_and_objects_it_cannot_read() {
    assert_rejected(&[
        "(let ((x (list 1))) (rplaca x x) (write-to-string x :circle nil))",
        "(let* ((a (make-array 4 :adjustable t :initial-element 0)) \
                (d (make-array 2 :displaced-to a :displaced-index-offset 2))) \
           (adjust-array a 1) \
           (write-to-string d))",
    ]);
}

#[test]
fn write_to_string_converts_the_case_of_unescaped_names_only() {
    let case = |name: &str, case: &str| {
        format!("(write-to-string (make-symbol \"{name}\") :case {case} :gensym nil)")
    };
    let cases = [
        ("ABC", ":upcase", "\"ABC\""),
        ("ABC", ":downcase", "\"abc\""),
        ("ABC", ":capitalize", "\"Abc\""),
        ("lower", ":upcase", "\"|lower|\""),
        ("lower", ":downcase", "\"|lower|\""),
        ("lower", ":capitalize", "\"|lower|\""),
    ]
    .map(|(name, keyword, expected)| {
        let form = case(name, keyword);
        CliEvalCase::new(form.clone(), form, expected)
    });
    assert_ncl_eval_cases(&cases);
}

#[test]
fn write_to_string_rejects_bad_keyword_arguments() {
    assert_rejected(&[
        "(write-to-string 1 :base)",
        "(write-to-string 1 :base :two)",
        "(write-to-string 1 :base -1)",
        "(write-to-string 1 :base 99)",
        "(write-to-string 1 :case :bogus)",
        "(write-to-string 1 :case 'upcase)",
        "(write-to-string 1 :case 5)",
        "(write-to-string 1 :length -1)",
        "(write-to-string 1 :length \"a\")",
        "(write-to-string 1 :level -1180591620717411303424)",
        "(write-to-string 1 :stream nil)",
        "(write-to-string 1 :bogus 1)",
        "(write-to-string 1 'bogus 1)",
        "(write-to-string 1 5 1)",
        "(write 1 :stream)",
        "(write 1 :bogus 2)",
    ]);
}

#[test]
fn logical_block_macros_reject_malformed_forms() {
    assert_rejected(&[
        "(macroexpand-1 '(pprint-logical-block ()))",
        "(macroexpand-1 '(pprint-logical-block (s)))",
        "(macroexpand-1 '(pprint-logical-block (1 nil)))",
        "(macroexpand-1 '(pprint-logical-block (s nil 5 \"x\")))",
        "(macroexpand-1 '(pprint-logical-block (s nil :bogus \"x\")))",
        "(macroexpand-1 '(pprint-logical-block (s nil :prefix)))",
        "(macroexpand-1 '(pprint-logical-block (s nil :prefix \"a\" :per-line-prefix \"b\")))",
        "(macroexpand-1 '(pprint-pop 1))",
        "(macroexpand-1 '(pprint-exit-if-list-exhausted 1))",
    ]);
}

#[test]
fn logical_block_operators_outside_a_block_fail_to_lower() {
    for form in ["(pprint-pop)", "(pprint-exit-if-list-exhausted)"] {
        let output = run_ncl(form);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{form}: {stderr}");
        assert!(
            stderr.starts_with("ncl: lowering error: EscapingControl")
                && stderr.contains("%PPRINT-BLOCK"),
            "{form}: {stderr}"
        );
    }
}

#[test]
fn logical_blocks_accept_the_standard_stream_designators() {
    assert_values(
        "T",
        &[
            "(consp (macroexpand-1 '(pprint-logical-block (nil nil))))",
            "(consp (macroexpand-1 '(pprint-logical-block (t nil))))",
        ],
    );
}

#[test]
fn operators_outside_a_block_and_empty_lists() {
    assert_values(
        "\"\"",
        &["(with-output-to-string (s) \
             (let ((*print-pretty* t)) (pprint-newline :mandatory s)))"],
    );
    assert_values(
        "\"NIL\"",
        &["(with-output-to-string (s) \
             (let ((*print-pretty* t)) \
               (pprint-logical-block (s nil) (write (pprint-pop) :stream s))))"],
    );
}

#[test]
fn the_dispatch_table_uses_the_current_table_by_default() {
    assert_values(
        "\"int\"",
        &[
            "(let ((*print-pprint-dispatch* (copy-pprint-dispatch nil))) \
             (set-pprint-dispatch 'integer \
               (lambda (s x) (declare (ignore x)) (write-string \"int\" s))) \
             (write-to-string 5 :pretty t))",
        ],
    );
    assert_values(
        "T",
        &[
            "(functionp (pprint-dispatch 5))",
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer #'car 1.5d0 table) \
               (functionp (pprint-dispatch 5 table)))",
        ],
    );
    assert_rejected(&["(set-pprint-dispatch 'integer #'car 0 nil)"]);
}

#[test]
fn hash_table_and_sorting_builtins_reject_bad_arguments() {
    assert_rejected(&[
        "(make-hash-table nil 1)",
        "(make-hash-table 5 1)",
        "(make-hash-table :size)",
        "(make-hash-table :test 'bogus)",
        "(make-hash-table :weakness 'bogus)",
        "(make-hash-table :size -1)",
        "(make-hash-table :size \"a\")",
        "(make-hash-table :rehash-size 'bogus)",
        "(make-hash-table :rehash-threshold 5)",
        "(sort 5 #'<)",
        "(sort (list 2 1) 5)",
        "(merge 'list 5 (list 1) #'<)",
        "(merge 'list (list 1) 5 #'<)",
        "(merge 'bogus (list 1) (list 2) #'<)",
        "(substitute 1 2 5)",
        "(substitute 1 2 (list 1) :bogus 1)",
        "(nsubstitute 1 2 5)",
        "(substitute-if 1 5 (list 1))",
        "(substitute 1 2 (list 1) :start 5)",
        "(substitute 1 2 (list 1) :count \"a\")",
        "(sort (list 2 1) #'< :bogus 1)",
        "(sort (list 2 1) #'< :key)",
        "(stable-sort (list 2 1) #'< :bogus 1)",
        "(merge 'list (list 1) (list 2) #'< :bogus 1)",
        "(merge 'list (list 1) (list 2) #'< :key)",
    ]);
}
