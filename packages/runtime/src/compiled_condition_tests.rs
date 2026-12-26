use crate::{Runtime, RuntimeError};
use ncl_conditions::{ConditionIdentifier, condition_class_of};

fn assert_condition_class(
    runtime: &mut Runtime,
    error: RuntimeError,
    expected: ConditionIdentifier,
) -> Result<(), Box<dyn std::error::Error>> {
    let RuntimeError::PendingCondition { condition, report } = error else {
        return Err(format!("expected condition: {error}").into());
    };
    let class = expected
        .class(&mut runtime.context, &runtime.object)
        .ok_or("condition class missing")?;
    assert_eq!(
        condition_class_of(&runtime.context, condition.get()).ok(),
        Some(class),
        "report: {report:?}"
    );
    Ok(())
}

fn assert_compiled_condition(
    source: &str,
    body: &str,
    expected: ConditionIdentifier,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let error = runtime.eval(source).err().ok_or("expected error")?;
    assert_condition_class(&mut runtime, error, expected)?;
    runtime.eval("(defparameter *rt-compiled-ran* nil)")?;
    let marked = format!("(funcall (compile nil '(lambda () (setq *rt-compiled-ran* t) {body})))");
    let error = runtime.eval(&marked).err().ok_or("expected error")?;
    assert_condition_class(&mut runtime, error, expected)?;
    let ran = runtime.eval("*rt-compiled-ran*")?;
    assert_eq!(runtime.format_result(ran), "T", "{body}");
    Ok(())
}

#[test]
fn unhandled_compiled_throw_keeps_its_condition_class() -> Result<(), Box<dyn std::error::Error>> {
    assert_compiled_condition(
        "(funcall (compile nil '(lambda () (throw 'nosuch 1))))",
        "(throw 'nosuch 1)",
        ConditionIdentifier::ControlError,
    )
}

#[test]
fn unhandled_compiled_car_keeps_its_condition_class() -> Result<(), Box<dyn std::error::Error>> {
    assert_compiled_condition(
        "(funcall (compile nil '(lambda () (car 9))))",
        "(car 9)",
        ConditionIdentifier::TypeError,
    )
}

#[test]
fn unhandled_compiled_error_keeps_its_condition_class() -> Result<(), Box<dyn std::error::Error>> {
    assert_compiled_condition(
        "(funcall (compile nil '(lambda () (error \"boom\"))))",
        "(error \"boom\")",
        ConditionIdentifier::SimpleError,
    )
}

#[test]
fn compiled_car_after_heap_exhaustion_keeps_its_type_error()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defparameter *rt-car-ran* nil)")?;
    let exhaustion = runtime
        .eval("(let ((chunks (make-array 9))) (dotimes (i 9) (setf (aref chunks i) (make-array 1000000))))")
        .err()
        .ok_or("expected exhaustion")?;
    assert_condition_class(
        &mut runtime,
        exhaustion,
        ConditionIdentifier::StorageCondition,
    )?;
    let error = runtime
        .eval("(funcall (compile nil '(lambda () (car 9))))")
        .err()
        .ok_or("expected type error")?;
    assert_condition_class(&mut runtime, error, ConditionIdentifier::TypeError)?;
    let error = runtime
        .eval("(funcall (compile nil '(lambda () (setq *rt-car-ran* t) (car 9))))")
        .err()
        .ok_or("expected type error")?;
    assert_condition_class(&mut runtime, error, ConditionIdentifier::TypeError)?;
    let ran = runtime.eval("*rt-car-ran*")?;
    assert_eq!(runtime.format_result(ran), "T");
    Ok(())
}
