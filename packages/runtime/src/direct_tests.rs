//! A directly evaluated form has to behave like the same form compiled.
//!
//! `(let () form)` is never evaluated directly, so it is the compiled reference.
use crate::{Runtime, RuntimeError};

const DEFINITIONS: &str = "
(defvar *count* 0)
(defun note () (setq *count* (+ *count* 1)))
(defun six (a b c d e f) (list a b c d e f))
(defun one (a) a)
(defun two-values () (values 1 2))
(defun no-values () (values))
(defun failing () (error \"boom\"))
(defun car-of (x) (car x))
(defun leaving () (throw 'nowhere 1))
(defun unbinding () (fmakunbound 'one) 1)
(let ((n 10)) (defun adder (x) (+ x n)))
";

fn runtime() -> Result<Runtime, RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime.eval(DEFINITIONS)?;
    Ok(runtime)
}

/// Evaluate `form`, returning its printed value or error and the number of
/// calls that were made without compiling.
fn run(runtime: &mut Runtime, form: &str) -> (Result<String, String>, usize) {
    let before = runtime.direct_calls;
    let result = match runtime.eval(form) {
        Ok(value) => Ok(runtime.format_result(value)),
        Err(error) => Err(error.to_string()),
    };
    (result, runtime.direct_calls - before)
}

fn count(runtime: &mut Runtime) -> Result<String, String> {
    run(runtime, "*count*").0
}

fn assert_same_as_compiled(runtime: &mut Runtime, form: &str, calls: usize) {
    let (direct, direct_calls) = run(runtime, form);
    let (compiled, compiled_calls) = run(runtime, &format!("(let () {form})"));
    assert_eq!(direct, compiled, "{form}");
    assert_eq!(direct_calls, calls, "direct calls of {form}");
    assert_eq!(compiled_calls, 0, "direct calls of compiled {form}");
}

#[test]
fn simple_calls_match_compiled_calls() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for (form, calls) in [
        ("(list)", 1),
        ("(one 1)", 1),
        ("(six 1 \"a\" #\\b :k t nil)", 1),
        (
            "(list '(1 (2 . 3) #(4)) 'symbol \"s\" 123456789012345678901234567890 1/2)",
            1,
        ),
        ("(list (list 'a) (length \"abc\") (six 1 2 3 4 5 6))", 4),
        ("(adder 1)", 1),
        ("(eq '#1=(a) '#1#)", 1),
        ("(eq '(a) '(a))", 1),
        ("(eq '#:g '#:g)", 1),
    ] {
        assert_same_as_compiled(&mut runtime, form, calls);
    }
    Ok(())
}

#[test]
fn only_the_primary_value_is_passed_on() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for (form, calls) in [
        ("(two-values)", 1),
        ("(no-values)", 1),
        ("(list (two-values) (no-values))", 3),
    ] {
        assert_same_as_compiled(&mut runtime, form, calls);
    }
    Ok(())
}

#[test]
fn errors_and_exits_match_compiled_calls() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for (form, calls) in [
        ("(failing)", 1),
        ("(car-of 5)", 1),
        ("(length 5)", 1),
        ("(leaving)", 1),
        ("(no-such-function 1)", 0),
        ("(list (no-such-function))", 0),
    ] {
        assert!(run(&mut runtime, form).0.is_err(), "{form} succeeds");
        assert_same_as_compiled(&mut runtime, form, calls);
    }
    Ok(())
}

#[test]
fn surplus_arguments_are_ignored_as_in_compiled_calls() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for form in ["(one 1 2)", "(six 1 2 3 4 5 6 7 8)"] {
        assert_same_as_compiled(&mut runtime, form, 1);
    }
    Ok(())
}

// A compiled call that is short of arguments reads whatever its registers hold,
// and zero for each absent parameter past the registers.
#[test]
fn missing_arguments_read_as_nil_in_registers_and_zero_past_them() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for (form, value) in [("(one)", "NIL"), ("(six 1)", "(1 NIL NIL NIL 0 0)")] {
        assert_eq!(run(&mut runtime, form), (Ok(value.to_owned()), 1), "{form}");
    }
    assert_same_as_compiled(&mut runtime, "(six 1 2 3 4)", 1);
    Ok(())
}

#[test]
fn a_failing_argument_stops_the_later_arguments() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    assert!(
        run(&mut runtime, "(list (note) (failing) (note))")
            .0
            .is_err()
    );
    assert_eq!(count(&mut runtime), Ok("1".to_owned()));
    Ok(())
}

#[test]
fn arguments_are_evaluated_left_to_right() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    assert_eq!(
        run(&mut runtime, "(list (note) (note) (note))"),
        (Ok("(1 2 3)".to_owned()), 4)
    );
    Ok(())
}

#[test]
fn an_operator_unbound_by_its_arguments_fails_as_compiled_code_does() -> Result<(), RuntimeError> {
    let (direct, _) = run(&mut runtime()?, "(one (unbinding))");
    let (compiled, _) = run(&mut runtime()?, "(let () (one (unbinding)))");
    assert!(direct.is_err(), "{direct:?}");
    assert_eq!(direct, compiled);
    Ok(())
}

#[test]
fn names_resolve_before_the_first_call_of_the_form() -> Result<(), RuntimeError> {
    let cases: [(&[&str], &str); 6] = [
        (
            &[],
            "(list (unintern 'zap) (eq 'zap (find-symbol \"ZAP\")))",
        ),
        (
            &["(make-package \"P1\")"],
            "(length (list (rename-package \"P1\" \"Q1\") 'p1::x))",
        ),
        (
            &["(make-package \"P2\")", "(defun p2::f (x) x :called)"],
            "(p2::f (rename-package \"P2\" \"Q2\"))",
        ),
        (&["(defun gone (x) x :called)"], "(gone (unintern 'gone))"),
        (
            &["(defmacro uninterning () \
                 '(progn (unintern 'qq) (null (symbol-package 'qq))))"],
            "(uninterning)",
        ),
        (
            &[
                "(make-package \"P3\")",
                "(defmacro renaming () \
                   '(progn (rename-package \"P3\" \"Q3\") (length (list 'p3::x))))",
            ],
            "(renaming)",
        ),
    ];
    for (setup, form) in cases {
        let mut results = Vec::new();
        for source in [form.to_owned(), format!("(let () {form})")] {
            let mut runtime = runtime()?;
            for definition in setup {
                runtime.eval(definition)?;
            }
            results.push(run(&mut runtime, &source));
        }
        let [(direct, calls), (compiled, _)] = &results[..] else {
            continue;
        };
        assert!(compiled.is_ok(), "{form}: {compiled:?}");
        assert_eq!(direct, compiled, "{form}");
        assert!(*calls > 0, "{form} was compiled");
    }
    Ok(())
}

#[test]
fn a_child_that_cannot_be_lowered_stops_the_whole_progn() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    runtime.eval("(defmacro broken () '(progn (note) (go missing)))")?;
    assert!(run(&mut runtime, "(broken)").0.is_err());
    assert_eq!(count(&mut runtime), Ok("0".to_owned()));
    Ok(())
}

#[test]
fn a_nested_load_passes_an_exit_to_its_caller() -> Result<(), RuntimeError> {
    let path = std::env::temp_dir().join(format!("ncl-direct-{}.lisp", std::process::id()));
    std::fs::write(&path, "(leaving-here)")?;
    let mut runtime = runtime()?;
    runtime.eval("(defun leaving-here () (throw 'done 7))")?;
    let form = format!("(catch 'done (load \"{}\") 2)", path.display());
    let (nested, calls) = run(&mut runtime, &form);
    std::fs::write(&path, "(let () (leaving-here))")?;
    let (compiled, _) = run(&mut runtime, &form);
    std::fs::remove_file(&path)?;
    assert_eq!(nested, compiled);
    assert_eq!(calls, 1);
    Ok(())
}

#[test]
fn values_survive_collection_between_arguments() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    runtime.set_gc_stress(true);
    assert_same_as_compiled(
        &mut runtime,
        "(six (copy-seq \"abc\") (list 'a) (copy-seq \"def\") (list 'b) '(c) (copy-seq \"g\"))",
        6,
    );
    Ok(())
}

#[test]
fn a_progn_from_a_macro_is_evaluated_child_by_child() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    runtime.eval(
        "(defmacro mixed () \
           '(progn (note) (let () (note)) (note) \
                   (progn (defun late () (note)) (late))))",
    )?;
    let (result, calls) = run(&mut runtime, "(mixed)");
    assert_eq!(result, Ok("4".to_owned()));
    assert_eq!(calls, 2);
    assert_eq!(count(&mut runtime), Ok("4".to_owned()));
    Ok(())
}

#[test]
fn other_forms_are_compiled() -> Result<(), RuntimeError> {
    let mut runtime = runtime()?;
    for form in [
        "(let () 1)",
        "(if t 1 2)",
        "*count*",
        "(car '(1))",
        "(funcall 'list 1)",
        "(list *count*)",
        "(list 1.5)",
        "(list #'one)",
        "((lambda (x) x) 1)",
        "(let () 1.5f0)",
        "(let () 2.5d0)",
        "(let () #P\"a.txt\")",
    ] {
        let (result, calls) = run(&mut runtime, form);
        assert!(result.is_ok(), "{form}: {result:?}");
        assert_eq!(calls, 0, "{form}");
    }
    Ok(())
}
