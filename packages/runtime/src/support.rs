use std::ptr::NonNull;

use ncl_codegen::{AbiError, RuntimeAbi, RuntimeFunction};
use ncl_object::{
    BuiltinIdentifier, CodeObject, ObjectError, Runtime as ObjectRuntime, Word, make_closure,
    make_value_cell,
};
use ncl_sys::{Thread, thread_layout};

#[cfg(test)]
use ncl_object::ThreadContext;
#[cfg(test)]
use ncl_sys::StorageCondition;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::RuntimeError;

pub use ncl_object::NativeInvocation;
mod declaration_warning;
mod macro_caller;
mod write_barrier;

#[cfg(test)]
use crate::macro_error::pending_condition_message;
pub use macro_caller::RuntimeMacroCaller;
#[cfg(test)]
pub use macro_caller::call_macro_function;
#[cfg(test)]
use macro_caller::expansion_boundary;

#[cfg(test)]
static MAKE_CLOSURE_FAILURE_THREAD: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub struct MakeClosureFailureGuard(usize);

#[cfg(test)]
impl Drop for MakeClosureFailureGuard {
    fn drop(&mut self) {
        let _ = MAKE_CLOSURE_FAILURE_THREAD.compare_exchange(
            self.0,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}

#[cfg(test)]
pub fn inject_make_closure_capacity_failure(
    context: &mut ThreadContext,
) -> MakeClosureFailureGuard {
    let thread = context.thread_access().identity();
    MAKE_CLOSURE_FAILURE_THREAD.store(thread, Ordering::SeqCst);
    MakeClosureFailureGuard(thread)
}

#[cfg(test)]
fn take_make_closure_capacity_failure(thread: NonNull<Thread>, capture_count: usize) -> bool {
    if capture_count == 0 {
        return false;
    }
    MAKE_CLOSURE_FAILURE_THREAD
        .compare_exchange(
            thread.as_ptr().addr(),
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_ok()
}

#[derive(Clone, Copy, Debug)]
pub struct NativeAbi<'a> {
    pub(crate) object: &'a ObjectRuntime,
    pub(crate) undefined_function_stub: usize,
    pub(crate) type_error_list_constant_index: Option<i64>,
}

impl RuntimeAbi for NativeAbi<'_> {
    fn builtin_address(&self, identifier: BuiltinIdentifier) -> Result<u64, AbiError> {
        self.object
            .builtin_address(identifier)
            .ok_or(AbiError::MissingBuiltin(identifier))
    }

    fn field_offset(&self, field: ncl_codegen::ContextField) -> Result<i32, AbiError> {
        let layout = thread_layout();
        let offset = match field {
            ncl_codegen::ContextField::TlabBump => layout.tlab_bump,
            ncl_codegen::ContextField::TlabLimit => layout.tlab_limit,
            ncl_codegen::ContextField::SafepointRequest => layout.safepoint_request,
            ncl_codegen::ContextField::MultipleValueArea => layout.mv,
            ncl_codegen::ContextField::Pending => layout.pending,
            ncl_codegen::ContextField::MultipleValueCount => layout.mv_count,
            ncl_codegen::ContextField::Handler => layout.handler,
            ncl_codegen::ContextField::Cleanup => layout.cleanup,
            ncl_codegen::ContextField::Catch => layout.catch,
            ncl_codegen::ContextField::RuntimeErrorFlags => layout.runtime_error_flags,
        };
        i32::try_from(offset).map_err(|_| AbiError::UnsupportedContextField(field))
    }

    fn stack_check(&self) -> Result<Option<ncl_codegen::StackCheck>, AbiError> {
        let limit_offset = i32::try_from(ncl_sys::thread_layout().stack_limit)
            .map_err(|_| AbiError::UnsupportedStackCheck)?;
        let signal_address = ncl_sys::function_address!(crate::signal::ncl_signal_stack_exhausted)
            .map_err(|_| AbiError::UnsupportedStackCheck)?;
        Ok(Some(ncl_codegen::StackCheck {
            limit_offset,
            signal_address,
        }))
    }
    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, AbiError> {
        match function {
            RuntimeFunction::SafepointSlow => ncl_sys::function_address!(ncl_sys::native_safepoint)
                .map_err(|error| RuntimeError::Native(error.to_string()))
                .map_err(|_| AbiError::UnsupportedRuntimeFunction(function)),
            RuntimeFunction::MakeClosure => ncl_sys::function_address!(native_make_closure)
                .map_err(|error| RuntimeError::Native(error.to_string()))
                .map_err(|_| AbiError::UnsupportedRuntimeFunction(function)),
            RuntimeFunction::MakeValueCell => ncl_sys::function_address!(native_make_value_cell)
                .map_err(|error| RuntimeError::Native(error.to_string()))
                .map_err(|_| AbiError::UnsupportedRuntimeFunction(function)),
            RuntimeFunction::SignalTypeError => {
                ncl_sys::function_address!(crate::signal::ncl_signal_type_error)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::WriteBarrier => {
                ncl_sys::function_address!(write_barrier::native_write_barrier)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::EnterCatch => {
                ncl_sys::function_address!(crate::nonlocal::native_enter_catch)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::LeaveCatch => {
                ncl_sys::function_address!(crate::nonlocal::native_leave_catch)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::EnterUnwindProtect => {
                ncl_sys::function_address!(crate::nonlocal::native_enter_unwind_protect)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::LeaveUnwindProtect => {
                ncl_sys::function_address!(crate::nonlocal::native_leave_unwind_protect)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::EnterProgv => {
                ncl_sys::function_address!(crate::nonlocal::native_enter_progv)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::EnterSingleBinding => {
                ncl_sys::function_address!(crate::nonlocal::native_enter_single_binding)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::LeaveProgv => {
                ncl_sys::function_address!(crate::nonlocal::native_leave_progv)
                    .map_err(|error| RuntimeError::Native(error.to_string()))
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))
            }
            RuntimeFunction::AllocateSlow
            | RuntimeFunction::Unwind
            | RuntimeFunction::Builtin
            | RuntimeFunction::ConstantTable => Err(AbiError::UnsupportedRuntimeFunction(function)),
            RuntimeFunction::UndefinedFunction => {
                Ok(u64::try_from(self.undefined_function_stub)
                    .map_err(|_| AbiError::UnsupportedRuntimeFunction(function))?)
            }
        }
    }

    fn constant_word_named(&self, name: ncl_codegen::ConstantName<'_>) -> Option<i64> {
        if name.as_str() == ncl_codegen::TYPE_ERROR_EXPECTED_LIST {
            return self.type_error_list_constant_index;
        }
        None
    }
}

#[cfg(test)]
#[path = "support/builtin_error_tests.rs"]
mod builtin_error_tests;

#[cfg(test)]
#[path = "support/native_abi_tests.rs"]
mod native_abi_tests;

pub extern "C" fn native_make_closure(
    thread: NonNull<Thread>,
    capture_count: Word,
    entry: Word,
) -> Word {
    ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let evaluator_access = invocation
            .context
            .evaluator_access::<crate::evaluator::EvaluatorAccess>();
        let ctx = &mut *invocation.context;
        let Ok(entry) = usize::try_from(entry.bits()) else {
            ctx.set_pending(ObjectError::Layout);
            return Word::NIL;
        };
        let Ok(capture_count) = capture_count
            .as_fixnum()
            .ok_or(ObjectError::Layout)
            .and_then(|count| usize::try_from(count).map_err(|_| ObjectError::Layout))
        else {
            ctx.set_pending(ObjectError::Layout);
            return Word::NIL;
        };
        // Every compiled function, nested ones included, is managed with its
        // own CODE object. A closure built with any other one would not keep
        // its code alive.
        let Some(code) = ctx.thread_access().code_owner(entry) else {
            ctx.set_pending(ObjectError::Layout);
            return Word::NIL;
        };
        let code = CodeObject::from_word(code);
        let object = evaluator_access
            .as_ref()
            .map_or(invocation.object, |access| access.object.as_ref());
        let captures = vec![Word::NIL; capture_count];
        #[cfg(test)]
        let result = if take_make_closure_capacity_failure(thread, capture_count) {
            // Keep the allocation error path reproducible without changing production behavior.
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
        } else {
            make_closure(ctx, object, entry, Word::NIL, Word::NIL, code, &captures)
        };
        #[cfg(not(test))]
        let result = make_closure(ctx, object, entry, Word::NIL, Word::NIL, code, &captures);
        match result {
            Ok(function) => function.as_word(),
            Err(error) => {
                ctx.set_pending(error);
                Word::NIL
            }
        }
    })
    .unwrap_or(Word::NIL)
}

pub extern "C" fn native_make_value_cell(thread: NonNull<Thread>, value: Word) -> Word {
    ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        match make_value_cell(invocation.context, invocation.object, value) {
            Ok(cell) => cell,
            Err(error) => {
                invocation.context.set_pending(error);
                Word::NIL
            }
        }
    })
    .unwrap_or(Word::NIL)
}

pub fn encode_maps(maps: &[ncl_codegen::SafepointMap]) -> Result<Vec<u8>, RuntimeError> {
    maps.iter().try_fold(Vec::new(), |mut bytes, map| {
        bytes.extend(
            map.encode()
                .map_err(|error| RuntimeError::Native(error.to_string()))?,
        );
        Ok(bytes)
    })
}
