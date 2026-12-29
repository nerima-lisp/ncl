use super::dispatch_impl::{dispatch, dispatch_with_context};
use super::{
    call_undefined, keyword_check_native, keyword_supplied_native, keyword_value_native,
    make_rest_list_native, wrong_argument_count_native,
};
use crate::{Runtime, support::NativeInvocation};
use ncl_object::{ObjectError, Word};

#[test]
fn rejects_null_thread_and_missing_native_context() -> Result<(), Box<dyn std::error::Error>> {
    let null = dispatch(0, 0, 0, 0, 0, 0, 0, std::ptr::null_mut());
    assert_eq!(null.count, 0);
    assert_eq!(null.value, Word::NIL.bits());
    let mut runtime = Runtime::new()?;
    let thread = runtime.context.thread_access().as_non_null();
    let result = dispatch(0, 0, 0, 0, 0, 0, 0, thread.as_ptr());
    assert_eq!(result.count, 0);
    assert_eq!(result.value, Word::NIL.bits());
    assert_eq!(runtime.context.take_pending(), None);
    Ok(())
}

#[test]
fn rejects_invalid_count_and_function_word() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut invocation = NativeInvocation {
        object: &runtime.object,
        context: &mut runtime.context,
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

#[test]
fn helpers_reject_a_missing_thread_and_context() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let nil = Word::NIL.bits();
    let registered = runtime.context.thread_access().as_non_null().as_ptr();
    for thread in [std::ptr::null_mut(), registered] {
        assert_eq!(make_rest_list_native(thread, 0, 0, 0, 0, 0, 0, 0), nil);
        assert_eq!(keyword_check_native(thread, 0, 0, 0, 0, 0, 0, 0), nil);
        assert_eq!(keyword_value_native(thread, 0, 0, 0, 0, 0, 0, 0), nil);
        assert_eq!(keyword_supplied_native(thread, 0, 0, 0, 0, 0, 0, 0), nil);
        assert_eq!(
            wrong_argument_count_native(thread, 0, 0, 0, 0, 0, 0, 0),
            nil
        );
    }
    for address in [0, u64::try_from(registered.addr())?] {
        assert_eq!(call_undefined(nil, address), (nil, 0));
    }
    assert_eq!(runtime.context.take_pending(), None);
    Ok(())
}

#[test]
fn helpers_report_bad_arguments_and_missing_builtins() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let thread = runtime.context.thread_access().as_non_null();
    let five = Word::fixnum(5).bits();
    for count in [Word::NIL.bits(), five] {
        let result = runtime.evaluation().invoke_native(|_| {
            let value = make_rest_list_native(thread.as_ptr(), 0, 0, 0, 0, 0, count, 0);
            (value, 0)
        });
        assert!(result.is_err(), "{result:?}");
    }
    runtime.eval(
        "(progn (fmakunbound 'ncl-ext::make-rest-list)
                (fmakunbound 'ncl-ext::keyword-value))",
    )?;
    let zero = Word::fixnum(0).bits();
    let rest_list = runtime.evaluation().invoke_native(|_| {
        let value = make_rest_list_native(thread.as_ptr(), 0, 0, 0, 0, 0, zero, zero);
        (value, 0)
    });
    assert!(rest_list.is_err(), "{rest_list:?}");
    let keyword = runtime.evaluation().invoke_native(|_| {
        let value = keyword_value_native(thread.as_ptr(), 0, 0, 0, 0, 0, 0, 0);
        (value, 0)
    });
    assert!(keyword.is_err(), "{keyword:?}");
    Ok(())
}

#[test]
fn rest_list_mixed_arguments_survive_gc_and_forwarding() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let text = ncl_object::make_string(&mut runtime.context, &runtime.object, &['x', 'y'])?;
    let text = ncl_object::HeapRootedWord::new(&runtime.context, text)?;
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let low = Word::fixnum(-(1_i64 << 62));
    let high = Word::fixnum((1_i64 << 62) - 1);
    let text_argument = text.get();
    let (list, _) = runtime.evaluation().invoke_native(|thread| {
        let value = make_rest_list_native(
            thread.as_ptr(),
            low.bits(),
            text_argument.bits(),
            high.bits(),
            0,
            0,
            Word::fixnum(3).bits(),
            Word::fixnum(0).bits(),
        );
        (value, 0)
    })?;
    assert_eq!(ncl_object::car(&runtime.context, list)?, low);
    let tail = ncl_object::cdr(&runtime.context, list)?;
    assert_eq!(ncl_object::car(&runtime.context, tail)?, text.get());
    assert_eq!(
        ncl_object::string_ref(&runtime.context, text.get(), 1)?,
        'y'
    );
    let tail = ncl_object::cdr(&runtime.context, tail)?;
    assert_eq!(ncl_object::car(&runtime.context, tail)?, high);
    assert_eq!(ncl_object::cdr(&runtime.context, tail)?, Word::NIL);
    Ok(())
}
