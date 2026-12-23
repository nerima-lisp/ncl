//! CLI coverage for `WRITE`, the `PPRINT-*` operators, logical blocks and the
//! pretty dispatch table.

#[path = "common/mod.rs"]
mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

/// Run `body` with the stream `s` while pretty printing at `margin` columns and
/// compare the collected string with `expected`, a `~S` rendering.
fn pretty(margin: usize, body: &str, expected: &str) -> CliEvalCase {
    CliEvalCase::new(
        body,
        format!(
            "(with-output-to-string (s) \
               (let ((*print-pretty* t) (*print-right-margin* {margin})) {body}))"
        ),
        expected,
    )
}

fn assert_cases(cases: &[(&str, &str)]) {
    let cases = cases
        .iter()
        .map(|(source, expected)| CliEvalCase::new(*source, *source, *expected))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

#[test]
fn write_binds_its_keyword_arguments() {
    assert_cases(&[
        ("(with-output-to-string (s) (write 5 :stream s))", "\"5\""),
        (
            "(with-output-to-string (s) (write 31 :stream s :base 16))",
            "\"1F\"",
        ),
        (
            "(with-output-to-string (s) (write \"a\" :stream s :escape nil))",
            "\"a\"",
        ),
        ("(write-to-string '(1 2 3) :length 1)", "\"(1 ...)\""),
        (
            "(write-to-string 1 :right-margin 10 :lines 1 :miser-width 1)",
            "\"1\"",
        ),
    ]);
}

#[test]
fn list_printers_break_at_the_right_margin() {
    assert_ncl_eval_cases(&[
        pretty(80, "(pprint-fill s '(1 2 3))", "\"(1 2 3)\""),
        pretty(4, "(pprint-linear s '(11 22 33))", "\"(11\n 22\n 33)\""),
        pretty(7, "(pprint-fill s '(11 22 33 44))", "\"(11 22\n 33 44)\""),
        pretty(80, "(pprint-tabular s '(1 2) t nil 4)", "\"(1   2)\""),
        pretty(80, "(pprint-linear s '(1 2) nil)", "\"1 2\""),
        pretty(80, "(pprint-linear s nil)", "\"()\""),
        pretty(80, "(pprint-linear s '(1 . 2))", "\"(1 . 2)\""),
        pretty(80, "(pprint-linear s 5)", "\"5\""),
        pretty(
            80,
            "(let ((*print-length* 1)) (pprint-linear s '(1 . 2)))",
            "\"(1 . 2)\"",
        ),
        pretty(
            80,
            "(let ((*print-length* 2)) (pprint-linear s '(1 2 3)))",
            "\"(1 2 ...)\"",
        ),
        pretty(
            80,
            "(let ((*print-level* 0)) (pprint-linear s '(1)))",
            "\"#\"",
        ),
    ]);
}

#[test]
fn logical_blocks_apply_newlines_indentation_and_tabs() {
    assert_ncl_eval_cases(&[
        pretty(
            80,
            "(pprint-logical-block (s '(1 2) :prefix \"(\" :suffix \")\") \
               (pprint-exit-if-list-exhausted) \
               (loop (write (pprint-pop) :stream s) \
                     (pprint-exit-if-list-exhausted) \
                     (write-char #\\Space s) \
                     (pprint-newline :fill s)))",
            "\"(1 2)\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil :prefix \"(\" :suffix \")\") \
               (write-string \"a\" s) (pprint-indent :block 2 s) \
               (pprint-newline :mandatory s) (write-string \"b\" s))",
            "\"(a\n   b)\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil :prefix \"(\" :suffix \")\") \
               (write-string \"ab\" s) (pprint-indent :current 0 s) \
               (pprint-newline :mandatory s) (write-string \"c\" s))",
            "\"(ab\n   c)\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil :prefix \"(\" :suffix \")\") \
               (write-string \"a\" s) (pprint-indent :block 7/2 s) \
               (pprint-newline :mandatory s) (write-string \"b\" s))",
            "\"(a\n     b)\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil :per-line-prefix \";; \") \
               (write-string \"a\" s) (pprint-newline :mandatory s) \
               (write-string \"b\" s))",
            "\";; a\n;; b\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil) \
               (write-string \"a\" s) (pprint-tab :line 4 1 s) (write-string \"b\" s))",
            "\"a   b\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil) \
               (write-string \"ab\" s) (pprint-tab :line-relative 2 0 s) \
               (write-string \"c\" s))",
            "\"ab  c\"",
        ),
        pretty(
            10,
            "(let ((*print-miser-width* 40)) \
               (pprint-logical-block (s nil) \
                 (write-string \"aaaaaa\" s) (pprint-newline :miser s) \
                 (write-string \"bbbbbb\" s)))",
            "\"aaaaaa\nbbbbbb\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil) \
               (pprint-logical-block (s '(2) :prefix \"[\" :suffix \"]\") \
                 (write (pprint-pop) :stream s)))",
            "\"[2]\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s 5) (write-string \"x\" s))",
            "\"5\"",
        ),
    ]);
}

#[test]
fn operators_do_nothing_without_pretty_printing() {
    assert_cases(&[(
        "(with-output-to-string (s) \
           (let ((*print-pretty* nil)) \
             (pprint-newline :mandatory s) \
             (pprint-indent :block 1 s) \
             (pprint-tab :line 8 1 s)))",
        "\"\"",
    )]);
}

#[test]
fn operators_reject_unknown_kinds() {
    assert_cases(&[
        (
            "(handler-case (pprint-newline :bogus) (error () :rejected))",
            ":REJECTED",
        ),
        (
            "(handler-case (pprint-indent :bogus 1) (error () :rejected))",
            ":REJECTED",
        ),
        (
            "(handler-case (pprint-tab :bogus 1 1) (error () :rejected))",
            ":REJECTED",
        ),
    ]);
}

#[test]
fn pprint_writes_a_newline_first() {
    assert_cases(&[("(with-output-to-string (s) (pprint '(1) s))", "\"\n(1)\"")]);
}

#[test]
fn the_dispatch_table_selects_by_type_and_priority() {
    assert_cases(&[
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"int\" s)) 0 table) \
               (write-to-string 5 :pretty t :pprint-dispatch table))",
            "\"int\"",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'fixnum \
                 (lambda (s x) (declare (ignore x)) (write-string \"high\" s)) 1 table) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"low\" s)) 0 table) \
               (write-to-string 5 :pretty t :pprint-dispatch table))",
            "\"high\"",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer (lambda (s x) (write x :stream s)) 0 table) \
               (set-pprint-dispatch 'integer nil 0 table) \
               (multiple-value-bind (function found) (pprint-dispatch 5 table) \
                 (list (with-output-to-string (s) (funcall function s 5)) found)))",
            "(\"5\" NIL)",
        ),
        (
            "(multiple-value-bind (function found) (pprint-dispatch \"a\" nil) \
               (list (with-output-to-string (s) (funcall function s \"a\")) found))",
            "(\"\\\"a\\\"\" NIL)",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"int\" s)) 0 table) \
               (write-to-string 'integer :pretty t :pprint-dispatch table))",
            "\"INTEGER\"",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write *print-escape* :stream s)) \
                 1/2 table) \
               (set-pprint-dispatch 'fixnum \
                 (lambda (s x) (declare (ignore x)) (write-string \"low\" s)) 0 table) \
               (let ((*print-pretty* t) (*print-pprint-dispatch* table)) \
                 (with-output-to-string (s) (princ 5 s))))",
            "\"NIL\"",
        ),
    ]);
}

#[test]
fn the_dispatch_table_takes_function_designators_and_real_priorities() {
    assert_cases(&[
        (
            "(progn \
               (defun dispatch-by-name (s x) (declare (ignore x)) (write-string \"named\" s)) \
               (let ((table (copy-pprint-dispatch nil))) \
                 (set-pprint-dispatch 'integer 'dispatch-by-name 0 table) \
                 (write-to-string 1 :pretty t :pprint-dispatch table)))",
            "\"named\"",
        ),
        (
            "(handler-case \
               (set-pprint-dispatch 'integer #'car 'high (copy-pprint-dispatch nil)) \
               (error () :rejected))",
            ":REJECTED",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'fixnum \
                 (lambda (s x) (declare (ignore x)) (write-string \"one\" s)) 1 table) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"large\" s)) \
                 3000000000 table) \
               (write-to-string 5 :pretty t :pprint-dispatch table))",
            "\"large\"",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'fixnum \
                 (lambda (s x) (declare (ignore x)) (write-string \"low\" s)) \
                 -1180591620717411303424 table) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"top\" s)) \
                 1180591620717411303424 table) \
               (write-to-string 5 :pretty t :pprint-dispatch table))",
            "\"top\"",
        ),
        (
            "(let ((table (copy-pprint-dispatch nil))) \
               (set-pprint-dispatch 'integer \
                 (lambda (s x) (declare (ignore x)) (write-string \"int\" s)) 0 table) \
               (let ((*print-pretty* t) (*print-pprint-dispatch* table)) \
                 (list (prin1-to-string 1) (princ-to-string 1) (write-to-string 1))))",
            "(\"int\" \"int\" \"int\")",
        ),
        (
            "(progn \
               (defstruct (tabled (:print-function \
                 (lambda (o s d) (declare (ignore o d)) (write-string \"struct\" s))))) \
               (let ((table (copy-pprint-dispatch nil))) \
                 (set-pprint-dispatch 'tabled \
                   (lambda (s x) (declare (ignore x)) (write-string \"table\" s)) 0 table) \
                 (with-output-to-string (s) \
                   (let ((*print-pretty* t) (*print-pprint-dispatch* table)) \
                     (prin1 (make-tabled) s)))))",
            "\"table\"",
        ),
    ]);
}

#[test]
fn logical_blocks_start_at_the_stream_column_and_accept_declarations() {
    assert_ncl_eval_cases(&[
        pretty(
            80,
            "(pprint-logical-block (s nil) (declare (ignorable s)) (write 7 :stream s))",
            "\"7\"",
        ),
        pretty(
            80,
            "(progn (write-string \"abc\" s) \
               (pprint-logical-block (s nil) \
                 (write-string \"d\" s) (pprint-newline :mandatory s) \
                 (write-string \"e\" s)))",
            "\"abcd\n   e\"",
        ),
        pretty(
            80,
            "(pprint-logical-block (s nil) \
               (write-string \"aaa\" s) (pprint-newline :linear s) (write-string \"b\" s) \
               (pprint-tab :section 4 1 s) (write-string \"c\" s))",
            "\"aaab   c\"",
        ),
    ]);
}
