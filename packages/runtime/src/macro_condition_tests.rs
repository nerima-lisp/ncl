use crate::{Runtime, RuntimeError};
use ncl_conditions::{ConditionIdentifier, condition_class_of};

fn check_condition(
    source: &str,
    expected: ConditionIdentifier,
    message: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let error = runtime
        .eval(source)
        .err()
        .ok_or("macro expansion must fail")?;
    let RuntimeError::PendingCondition { condition, report } = error else {
        return Err(format!("expected a preserved condition: {error}").into());
    };
    let expected = expected
        .class(&mut runtime.context, &runtime.object)
        .ok_or("expected condition class is missing")?;
    assert_eq!(
        condition_class_of(&runtime.context, condition.get()).ok(),
        Some(expected),
        "report: {report:?}"
    );
    assert!(
        report.as_deref().is_some_and(|text| text.contains(message)),
        "{report:?}"
    );
    Ok(())
}

#[test]
fn macro_expansion_preserves_undefined_function() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(defmacro w1-missing () (w1-nonexistent-function)) (w1-missing)",
        ConditionIdentifier::UndefinedFunction,
        "The function W1-NONEXISTENT-FUNCTION is undefined.",
    )
}

#[test]
fn macro_expansion_preserves_type_error() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(defmacro w1-type () (car 7)) (w1-type)",
        ConditionIdentifier::TypeError,
        "7",
    )
}

#[test]
fn macro_expansion_preserves_user_error() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(defmacro w1-error () (error \"macro failure\")) (w1-error)",
        ConditionIdentifier::SimpleError,
        "macro failure",
    )
}

#[test]
fn local_macro_expansion_preserves_undefined_function() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(macrolet ((w1-local () (w1-nonexistent-function))) (w1-local))",
        ConditionIdentifier::UndefinedFunction,
        "The function W1-NONEXISTENT-FUNCTION is undefined.",
    )
}

#[test]
fn local_macro_expansion_preserves_user_error() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(macrolet ((w1-local () (error \"local failure\"))) (w1-local))",
        ConditionIdentifier::SimpleError,
        "local failure",
    )
}

#[test]
fn local_macro_expansion_preserves_type_error() -> Result<(), Box<dyn std::error::Error>> {
    check_condition(
        "(macrolet ((w1-local () (car 7))) (w1-local))",
        ConditionIdentifier::TypeError,
        "7",
    )
}

#[test]
fn local_macro_failure_does_not_poison_next_evaluation() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    assert!(runtime.eval("(macrolet ((m () (w1-absent))) (m))").is_err());
    let value = runtime.eval("42")?;
    assert_eq!(runtime.format_result(value), "42");
    Ok(())
}

#[test]
fn compiled_macro_failure_does_not_poison_next_evaluation() -> Result<(), Box<dyn std::error::Error>>
{
    for body in ["(w1-absent)", "(car 7)", "(error \"boom\")"] {
        let mut runtime = Runtime::new()?;
        runtime.eval(&format!("(defmacro w1-broken () {body})"))?;
        assert!(runtime.eval("(w1-broken)").is_err(), "{body}");
        let value = runtime.eval("(+ 20 22)")?;
        assert_eq!(runtime.format_result(value), "42", "{body}");
    }
    Ok(())
}

#[test]
fn setf_expander_failure_does_not_poison_next_evaluation() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    runtime.eval("(define-setf-expander w1-place () (error \"boom\"))")?;
    assert!(runtime.eval("(setf (w1-place) 1)").is_err());
    let value = runtime.eval("(+ 20 22)")?;
    assert_eq!(runtime.format_result(value), "42");
    Ok(())
}

#[test]
fn local_macro_error_does_not_fail_the_next_macro() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    assert!(
        runtime
            .eval("(macrolet ((m () (error \"boom\"))) (m))")
            .is_err()
    );
    let value = runtime.eval("(list (when t 1) 2)")?;
    assert_eq!(runtime.format_result(value), "(1 2)");
    Ok(())
}

#[test]
fn local_macro_reports_an_error_from_a_funcalled_function() -> Result<(), Box<dyn std::error::Error>>
{
    let source = "(defun w1-fail () (error \"boom\"))";
    for call in ["(funcall (quote w1-fail))", "(apply (quote w1-fail) nil)"] {
        let expansion = format!("{source} (macrolet ((m () {call})) (m))");
        check_condition(&expansion, ConditionIdentifier::SimpleError, "boom")?;
    }
    Ok(())
}

#[test]
fn every_expansion_entry_reports_a_leftover_exit_once() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_types::DeftypeExpanderCaller;
    let mut runtime = Runtime::new()?;
    for source in ["(when t 1)", "(macrolet ((m () 1)) (m))"] {
        runtime.context.set_non_local_exit(true);
        let error = runtime.eval(source).err().ok_or("expansion must fail")?;
        assert!(
            error.to_string().contains("ControlError"),
            "{source}: {error}"
        );
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), "1", "{source}");
    }
    let function = runtime.eval("(function (lambda (form &optional environment) form))")?;
    let mut caller = crate::support::RuntimeMacroCaller::new(runtime.evaluator.clone());
    runtime.context.set_non_local_exit(true);
    assert_eq!(
        caller.call_expander(
            &mut runtime.context,
            &runtime.object,
            function,
            ncl_object::Word::NIL
        ),
        Err(ncl_object::ObjectError::ControlError)
    );
    assert!(!runtime.context.take_non_local_exit());
    let name = ncl_compiler_front::SymbolRef::interned("COMMON-LISP-USER", "M");
    runtime.context.set_non_local_exit(true);
    assert_eq!(
        ncl_compiler_front::MacroCaller::call_local_macro(
            &mut caller,
            &mut runtime.context,
            &runtime.object,
            &name,
            function,
            ncl_object::Word::NIL,
            ncl_object::Word::NIL
        ),
        Err(ncl_compiler_front::FrontError::MacroExpansion {
            name: name.clone(),
            detail: ncl_object::ObjectError::ControlError.to_string(),
        })
    );
    assert!(!runtime.context.take_non_local_exit());
    Ok(())
}
