//! Float results are allocated once, and a failed allocation is signaled as the
//! generic builtin signals it.

use std::ptr::NonNull;

use super::{native_add_fast, native_mul_fast, native_sub_fast};
use crate::object_fast::call_generic;
use crate::support::NativeInvocation;
use crate::{Runtime, RuntimeError};
use ncl_conditions::condition_report;
use ncl_object::{BuiltinPackage, DoubleFloat, HeapRootedWord, ObjectError, Word, double_value};
use ncl_sys::Thread;

/// A native entry of two arguments.
type Entry = extern "C" fn(NonNull<Thread>, Word, Word) -> Word;

/// What a native call leaves: its value, the error and the condition's report.
type Outcome = (Word, Option<ObjectError>, Option<String>);

/// Make a native call in which only `allocations` can succeed.
fn outcome(
    runtime: &mut Runtime,
    allocations: usize,
    call: impl FnOnce(NonNull<Thread>) -> Word,
) -> Result<Outcome, RuntimeError> {
    let object = &runtime.object;
    let context = &mut runtime.context;
    let thread = context.thread_access().as_non_null();
    let mut invocation = NativeInvocation { object, context };
    let limit = |invocation: &mut NativeInvocation<'_>, count| {
        let access = invocation.context.thread_access();
        access.set_fail_allocation_after_for_test(count)
    };
    limit(&mut invocation, allocations).map_err(ObjectError::from)?;
    let installed = NonNull::from(&mut invocation).cast();
    let previous = ncl_sys::replace_native_context(thread, Some(installed));
    let word = call(thread);
    let _ = ncl_sys::replace_native_context(thread, previous);
    limit(&mut invocation, usize::MAX).map_err(ObjectError::from)?;
    let error = invocation.context.take_pending_runtime_errors().object;
    let condition = invocation.context.take_pending_condition();
    let report = condition.and_then(|word| condition_report(&runtime.context, word));
    Ok((word, error, report))
}

#[test]
fn float_arithmetic_allocates_only_its_result_and_reports_a_full_heap() -> Result<(), RuntimeError>
{
    let mut runtime = Runtime::new()?;
    let left = runtime.eval("1.5")?;
    let left = HeapRootedWord::new(&runtime.context, left)?;
    let right = runtime.eval("2.5d0")?;
    let right = HeapRootedWord::new(&runtime.context, right)?;
    let entries: [(&'static str, Entry, f64); 3] = [
        ("+", native_add_fast, 4.0),
        ("-", native_sub_fast, -1.0),
        ("*", native_mul_fast, 3.75),
    ];
    for (name, entry, expected) in entries {
        let (word, error, report) = outcome(&mut runtime, 1, |thread| {
            entry(thread, left.get(), right.get())
        })?;
        assert_eq!((error, report), (None, None), "{name}");
        let value = double_value(&runtime.context, DoubleFloat::from_word(word))?;
        assert_eq!(value.to_bits(), expected.to_bits(), "{name}");

        let direct = outcome(&mut runtime, 0, |thread| {
            entry(thread, left.get(), right.get())
        })?;
        let generic = outcome(&mut runtime, 0, |thread| {
            let operands = [left.get(), right.get()];
            call_generic(thread, BuiltinPackage::CommonLisp, name, operands)
        })?;
        assert_eq!(direct, generic, "{name}");
        let report = direct.2.as_deref();
        assert_eq!(report, Some("STORAGE-CONDITION condition"), "{name}");
    }
    Ok(())
}
