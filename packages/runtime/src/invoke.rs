//! Entering native code from Rust and collecting what it left behind.
use std::ptr::NonNull;

use ncl_object::{
    CodeObject, Function, HeapRootedWord, ObjectError, ThreadContext, Word, function_code,
};
use ncl_sys::{CodeObjectMetadata, CodePtr, invoke_entry_with_function};

use crate::native_error::{self, native_failure};
use crate::support::NativeInvocation;
use crate::{Runtime, RuntimeError};

/// A form that has been compiled and published but has not run.
pub struct CompiledForm {
    pub code: CodePtr,
    pub metadata: CodeObjectMetadata,
    pub function: HeapRootedWord,
    pub nested: Vec<CodePtr>,
}

impl Runtime {
    /// Run the entry of a compiled form.
    pub(crate) fn run_compiled(
        &mut self,
        form: &CompiledForm,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        self.invoke_compiled(&form.code, &form.metadata, form.function.get())
    }

    /// Keep the code of a compiled form for as long as the runtime.
    pub(crate) fn keep_code(&self, form: CompiledForm) {
        self.evaluator.push_code(form.code);
        for code in form.nested {
            self.evaluator.push_code(code);
        }
    }

    /// Run the entry of a freshly compiled function.
    pub(crate) fn invoke_compiled(
        &mut self,
        code: &CodePtr,
        metadata: &CodeObjectMetadata,
        function: Word,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let code_object = function_code(&self.context, Function::from_word(function))?;
        self.invoke_native(code_object, |context| {
            let thread = context.thread_access().as_non_null();
            invoke_entry_with_function(
                code,
                metadata.entry_offset,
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
        code_object: CodeObject,
        enter: impl FnOnce(&mut ThreadContext) -> (u64, u64),
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let entry_codes = &self.evaluator;
        let context = &mut self.context;
        let depth = context.dynamic_frame_depth();
        let thread = context.thread_access().as_non_null();
        let mut native_context = NativeInvocation {
            object: &self.object,
            context,
            code: code_object,
            entry_codes,
        };
        let previous = ncl_sys::replace_native_context(
            thread,
            Some(NonNull::from(&mut native_context).cast()),
        );
        if previous.is_none() {
            // Nested invocations must retain pending errors for their caller.
            let _ = native_context.context.take_pending_runtime_errors();
        }
        let result = enter(native_context.context);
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
        if let Some(error) = native_runtime_error {
            return Err(error);
        }
        if previous.is_none()
            && pending_errors.native.is_some()
            && let Some(error) = context.take_pending()
        {
            let mut pending = self.evaluator.pending_undefined_function_condition_mut();
            context.finish_non_local_exit(depth)?;
            return Err(native_error::pending_object_error(
                context,
                error,
                &mut pending,
            )?);
        }
        if let Some(error) = pending_errors.lisp
            && let Some(converter) = self.object.lisp_error_converter()
        {
            let converted = converter(context, &self.object, error);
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
            let mapped_error = {
                let mut pending = self.evaluator.pending_undefined_function_condition_mut();
                native_error::pending_object_error(context, error, &mut pending)?
            };
            if previous.is_none() {
                context.finish_non_local_exit(depth)?;
            }
            return Err(mapped_error);
        }
        if context.finish_non_local_exit(depth)? {
            // Nested evaluation can pass the exit to its compiled caller.
            if previous.is_some() {
                context.set_non_local_exit(true);
                return Err(ObjectError::NonLocalExit.into());
            }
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
