//! Float results are allocated once, and a failed allocation is reported.

use crate::{Runtime, RuntimeError, RuntimeFunctionCaller};
use ncl_object::typed::FunctionDesignator;
use ncl_object::{
    DoubleFloat, FunctionArguments, FunctionCaller, FunctionObject, HeapRootedWord, MultipleValues,
    ObjectError, StorageCondition, Word, double_value,
};

/// Call the compiled function named `name` when only `allocations` can succeed.
fn call(
    runtime: &mut Runtime,
    name: &str,
    operands: &[HeapRootedWord; 2],
    allocations: usize,
) -> Result<Word, RuntimeError> {
    let function = runtime.eval(&format!("#'{name}"))?;
    let function = FunctionObject::try_from(function)?;
    let arguments = [operands[0].get(), operands[1].get()];
    let access = runtime.context.thread_access();
    access
        .set_fail_allocation_after_for_test(allocations)
        .map_err(ObjectError::from)?;
    let result = RuntimeFunctionCaller.call_function(
        &mut runtime.context,
        &runtime.object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&arguments),
        &mut MultipleValues::new(),
    );
    let access = runtime.context.thread_access();
    access
        .set_fail_allocation_after_for_test(usize::MAX)
        .map_err(ObjectError::from)?;
    Ok(result?)
}

#[test]
fn float_arithmetic_allocates_only_its_result_and_reports_a_full_heap() -> Result<(), RuntimeError>
{
    let mut runtime = Runtime::new()?;
    let left = runtime.eval("1.5")?;
    let left = HeapRootedWord::new(&runtime.context, left)?;
    let right = runtime.eval("2.5d0")?;
    let right = HeapRootedWord::new(&runtime.context, right)?;
    let operands = [left, right];
    for (name, operator, expected) in [
        ("float-sum", "+", 4.0_f64),
        ("float-difference", "-", -1.0),
        ("float-product", "*", 3.75),
    ] {
        runtime.eval(&format!("(defun {name} (a b) ({operator} a b))"))?;
        let word = call(&mut runtime, name, &operands, 1)?;
        let value = double_value(&runtime.context, DoubleFloat::from_word(word))?;
        assert_eq!(value.to_bits(), expected.to_bits(), "{operator}");
        assert!(
            matches!(
                call(&mut runtime, name, &operands, 0),
                Err(RuntimeError::Object(ObjectError::Storage(
                    StorageCondition::CapacityExceeded
                )))
            ),
            "{operator}"
        );
    }
    Ok(())
}
