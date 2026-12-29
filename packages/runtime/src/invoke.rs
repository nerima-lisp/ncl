//! Entering native code from Rust and collecting what it left behind.
use std::ptr::NonNull;

use ncl_object::{HeapRootedWord, ObjectError, Word};
use ncl_sys::invoke_entry_with_function_address;

use crate::native_error::{self, native_failure};
use crate::support::NativeInvocation;
use crate::{Evaluation, RuntimeError};

/// A form that has been compiled and published but has not run.
pub struct CompiledForm {
    pub entry: usize,
    pub function: HeapRootedWord,
}

impl Evaluation<'_> {
    /// Run the entry of a compiled form.
    pub(crate) fn run_compiled(
        &mut self,
        form: &CompiledForm,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        self.invoke_compiled(form.entry, form.function.get())
    }

    /// Run the entry of a freshly compiled function.
    pub(crate) fn invoke_compiled(
        &mut self,
        entry: usize,
        function: Word,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        self.invoke_native(|thread| {
            invoke_entry_with_function_address(
                entry,
                thread.as_ptr(),
                function.bits(),
                0,
                [0; 4],
                0,
            )
        })
    }

    /// Run `enter` under a native invocation context and turn the errors,
    /// conditions and non-local exits it left behind into a Rust result.
    pub(crate) fn invoke_native(
        &mut self,
        enter: impl FnOnce(NonNull<ncl_sys::Thread>) -> (u64, u64),
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let context = &mut *self.context;
        let depth = context.dynamic_frame_depth();
        let thread = context.thread_access().as_non_null();
        let mut native_context = NativeInvocation {
            object: &self.access.object,
            context,
        };
        let previous = ncl_sys::replace_native_context(
            thread,
            Some(NonNull::from(&mut native_context).cast()),
        );
        if previous.is_none() {
            // Nested invocations must retain pending errors for their caller.
            let _ = native_context.context.take_pending_runtime_errors();
        }
        let result = enter(thread);
        let pending_errors = native_context.context.take_pending_runtime_errors();
        let native_runtime_error = match pending_errors.native {
            Some(error) => native_error::signal_pending_native_error(
                native_context.context,
                native_context.object,
                error,
            )
            .err()
            .map(Into::into),
            None => None,
        };
        let _ = ncl_sys::replace_native_context(thread, previous);
        let ((value, value_count), _) = (result, native_context);
        // Leaving the outermost call unwinds every frame, on the error paths too.
        if previous.is_none() {
            context.release_stack_reserve();
        }
        if let Some(error) = native_runtime_error {
            return Err(error);
        }
        if previous.is_none()
            && pending_errors.native.is_some()
            && let Some(error) = context.take_pending()
        {
            let mut pending = None;
            context.finish_non_local_exit(depth);
            let mapped = native_error::pending_object_error(context, error, &mut pending)?;
            if let Some(condition) = pending {
                self.access
                    .evaluator
                    .set_pending_undefined_function_condition(condition);
            }
            return Err(mapped);
        }
        if let Some(error) = pending_errors.lisp
            && let Some(converter) = self.access.object.lisp_error_converter()
        {
            let converted = converter(context, &self.access.object, error);
            let converted_errors = context.take_pending_runtime_errors();
            let condition = converted?;
            context.set_pending_condition(condition);
            if let Some(error) = converted_errors.native {
                return Err(native_failure(error));
            }
            if let Some(error) = converted_errors.object {
                return Err(error.into());
            }
        }
        if let Some(error) = pending_errors.object {
            let mut pending = None;
            let mapped_error = native_error::pending_object_error(context, error, &mut pending)?;
            if let Some(condition) = pending {
                self.access
                    .evaluator
                    .set_pending_undefined_function_condition(condition);
            }
            if previous.is_none() {
                context.finish_non_local_exit(depth);
            }
            return Err(mapped_error);
        }
        // Nested evaluation can pass the exit to its compiled caller.
        if previous.is_some() && context.is_unwinding() {
            context.discard_suspended_exits(depth);
            return Err(ObjectError::NonLocalExit.into());
        }
        if context.finish_non_local_exit(depth) {
            return Err(ObjectError::ControlError.into());
        }
        let value_count = usize::try_from(value_count).map_err(|_| ObjectError::Layout)?;
        let values = context
            .thread_access()
            .multiple_values()
            .get(..value_count)
            .ok_or(ObjectError::Layout)?
            .to_vec();
        Ok((Word::from_bits(value), values))
    }
}
