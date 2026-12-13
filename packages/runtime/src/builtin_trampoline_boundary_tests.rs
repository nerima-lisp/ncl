use super::dispatch_impl::{dispatch, dispatch_with_context};
use crate::{Runtime, support::NativeInvocation};
use ncl_object::{ObjectError, Word, make_code_object};

#[test]
fn rejects_null_thread_and_missing_native_context() -> Result<(), Box<dyn std::error::Error>> {
    let null = dispatch(0, 0, 0, 0, 0, 0, 0, 0);
    assert_eq!(null.count, 0);
    assert_eq!(null.value, Word::NIL.bits());
    let mut runtime = Runtime::new()?;
    let thread = runtime.context.thread_access().as_non_null();
    let address = u64::try_from(thread.as_ptr().addr())?;
    let result = dispatch(0, 0, 0, 0, 0, 0, 0, address);
    assert_eq!(result.count, 0);
    assert_eq!(result.value, Word::NIL.bits());
    assert_eq!(runtime.context.take_pending(), None);
    Ok(())
}

#[test]
fn rejects_invalid_count_and_function_word() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let code = make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let mut invocation = NativeInvocation {
        object: &runtime.object,
        context: &mut runtime.context,
        code,
        entry_codes: &runtime.evaluator,
    };
    let above_limit = i64::try_from(ncl_sys::CALL_ARGUMENTS_LIMIT)? + 1;
    for count in [Word::NIL, Word::fixnum(-1), Word::fixnum(above_limit)] {
        let result =
            dispatch_with_context(&mut invocation, count.bits(), [0; 4], 0, Word::NIL.bits());
        assert_eq!(result.count, 0);
        assert_eq!(invocation.context.take_pending(), Some(ObjectError::Layout));
    }
    let result = dispatch_with_context(
        &mut invocation,
        Word::fixnum(0).bits(),
        [0; 4],
        0,
        Word::NIL.bits(),
    );
    assert_eq!(result.count, 0);
    assert_eq!(
        invocation.context.take_pending(),
        Some(ObjectError::Unbound)
    );
    Ok(())
}
