use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ncl_object::{HeapRootedWord, Runtime as ObjectRuntime, Word};
use ncl_sys::CodePtr;

use crate::RuntimeError;
use crate::support::{self, NativeAbi};
use ncl_sys::{
    CodeObjectMetadata, SafepointMap, SourceLocation, activate_code, activate_code_registry,
    alloc_code, seal_code, synchronize_code, write_code,
};

#[path = "evaluator/function_objects.rs"]
mod function_objects;
#[cfg(test)]
#[path = "evaluator/publication_tests.rs"]
mod publication_tests;

pub struct EvaluatorState {
    /// The builtin trampolines, which live as long as the runtime.
    _builtin_code: Mutex<Vec<CodePtr>>,
    pub(crate) undefined_function_stub: usize,
}

pub struct NativeCompilation {
    pub(crate) code: CodePtr,
    entry_offset: usize,
    size: usize,
    frame_size: u32,
    function_name: String,
    safepoint_maps: Vec<ncl_codegen::SafepointMap>,
}

pub fn prepare_type_error_constants(module: &mut ncl_opt::Module) -> Vec<Option<i64>> {
    module.functions.sort_by_key(|function| function.id);
    module
        .functions
        .iter_mut()
        .map(prepare_type_error_constant)
        .collect()
}

fn prepare_type_error_constant(function: &mut ncl_ir::Function) -> Option<i64> {
    let needs_constant = function.blocks.iter().any(|block| {
        block.ops.iter().any(|op| {
            matches!(
                &op.kind,
                ncl_ir::OpKind::Prim {
                    op: ncl_ir::Prim::Car | ncl_ir::Prim::Cdr,
                    ..
                }
            )
        })
    });
    if needs_constant {
        #[cfg(target_pointer_width = "64")]
        let index = i64::from_ne_bytes(function.constants.len().to_ne_bytes());
        #[cfg(target_pointer_width = "32")]
        let index = i64::from(u32::from_ne_bytes(function.constants.len().to_ne_bytes()));
        function.constants.push(ncl_ir::Constant::Symbol {
            package: "COMMON-LISP".to_owned(),
            name: "LIST".to_owned(),
        });
        Some(index)
    } else {
        None
    }
}

impl NativeCompilation {
    pub(crate) fn entry_address(&self) -> Result<usize, RuntimeError> {
        self.code
            .address()
            .checked_add(self.entry_offset)
            .ok_or_else(|| ncl_sys::CodeError::OutOfBounds.into())
    }

    pub(crate) fn into_metadata(self) -> Result<(CodePtr, CodeObjectMetadata), RuntimeError> {
        let map_bytes = support::encode_maps(&self.safepoint_maps)?;
        let safepoint_map = SafepointMap::decode(&map_bytes, self.safepoint_maps.len())?;
        let metadata = CodeObjectMetadata {
            entry_offset: self.entry_offset,
            size: self.size,
            frame_words: u16::try_from(self.frame_size / 8)
                .map_err(|_| RuntimeError::Native("frame is too large".to_owned()))?,
            function_name: self.function_name,
            source_locations: Vec::<SourceLocation>::new(),
            constant_slots: Vec::new(),
            safepoint_map,
            debug_table: Vec::new(),
        };
        Ok((self.code, metadata))
    }
}

struct EvaluatorLocalState {
    pending_undefined_function_condition: RefCell<Option<HeapRootedWord>>,
    storage_condition: RefCell<Option<HeapRootedWord>>,
}

#[derive(Clone)]
pub struct EvaluatorService {
    pub(crate) state: Arc<EvaluatorState>,
    local: Rc<EvaluatorLocalState>,
}

impl fmt::Debug for EvaluatorService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EvaluatorService")
            .finish_non_exhaustive()
    }
}

impl EvaluatorService {
    pub(crate) fn new(code: Vec<CodePtr>, undefined_function_stub: usize) -> Self {
        Self {
            state: Arc::new(EvaluatorState {
                _builtin_code: Mutex::new(code),
                undefined_function_stub,
            }),
            local: Rc::new(EvaluatorLocalState {
                pending_undefined_function_condition: RefCell::new(None),
                storage_condition: RefCell::new(None),
            }),
        }
    }

    pub(crate) fn set_storage_condition(&self, condition: HeapRootedWord) {
        *self.local.storage_condition.borrow_mut() = Some(condition);
    }

    pub(crate) fn storage_condition(&self) -> Option<Word> {
        self.local
            .storage_condition
            .borrow()
            .as_ref()
            .map(HeapRootedWord::get)
    }

    pub(crate) fn pending_undefined_function_condition(&self) -> Option<Word> {
        self.local
            .pending_undefined_function_condition
            .borrow()
            .as_ref()
            .map(HeapRootedWord::get)
    }

    pub(crate) fn clear_pending_undefined_function_condition(&self) {
        *self.local.pending_undefined_function_condition.borrow_mut() = None;
    }

    pub(crate) fn set_pending_undefined_function_condition(&self, condition: HeapRootedWord) {
        *self.local.pending_undefined_function_condition.borrow_mut() = Some(condition);
    }
}

#[cfg(test)]
use ncl_object::NativeInvocation;

/// Typed services available to native callbacks during an evaluator invocation.
#[derive(Debug)]
pub struct EvaluatorAccess {
    pub(crate) evaluator: EvaluatorService,
    pub(crate) object: Rc<ObjectRuntime>,
    pub(crate) compilation: crate::CompilationState,
}

impl EvaluatorAccess {
    pub(crate) const fn new(
        evaluator: EvaluatorService,
        object: Rc<ObjectRuntime>,
        compilation: crate::CompilationState,
    ) -> Self {
        Self {
            evaluator,
            object,
            compilation,
        }
    }
}

/// Allocate code storage; when its capacity is exhausted, release dead code
/// with a full collection and try once more.
pub fn alloc_code_collecting(
    bytes: usize,
    alloc: &mut dyn FnMut(usize) -> Result<CodePtr, ncl_sys::CodeError>,
    collect: &mut dyn FnMut() -> Result<(), ncl_object::ObjectError>,
) -> Result<CodePtr, RuntimeError> {
    match alloc(bytes) {
        Err(ncl_sys::CodeError::CapacityExceeded) => {
            collect()?;
            Ok(alloc(bytes)?)
        }
        other => Ok(other?),
    }
}

impl crate::Evaluation<'_> {
    pub(crate) fn compile_native(
        &mut self,
        function: &ncl_ir::Function,
        type_error_list_constant_index: Option<i64>,
    ) -> Result<NativeCompilation, RuntimeError> {
        let abi = NativeAbi {
            object: &self.access.object,
            undefined_function_stub: self.access.evaluator.state.undefined_function_stub,
            type_error_list_constant_index,
        };
        #[cfg(target_arch = "aarch64")]
        let compiled =
            ncl_codegen::compile_function_aarch64_preserving_multiple_values(function, &abi);
        #[cfg(not(target_arch = "aarch64"))]
        let compiled =
            ncl_codegen::compile_function_x86_64_preserving_multiple_values(function, &abi);
        let compiled = compiled.map_err(|error| RuntimeError::Native(error.to_string()))?;
        let mut code = alloc_code_collecting(compiled.code.len(), &mut alloc_code, &mut || {
            self.context.collect(true)
        })?;
        write_code(&mut code, 0, &compiled.code)?;
        Ok(NativeCompilation {
            code,
            entry_offset: usize::try_from(compiled.entry_offset)
                .map_err(|_| RuntimeError::Native("entry offset is too large".to_owned()))?,
            size: compiled.code.len(),
            frame_size: compiled.frame_size,
            function_name: function.name.clone(),
            safepoint_maps: compiled.safepoint_maps,
        })
    }

    pub(crate) fn publish_native_with_entry<'a>(
        &mut self,
        entry: &mut (&'a ncl_ir::Function, (CodePtr, CodeObjectMetadata)),
        rest: &mut [(&'a ncl_ir::Function, (CodePtr, CodeObjectMetadata))],
    ) -> Result<(), RuntimeError> {
        let mut registered = 0;
        let publication = (|| -> Result<(), RuntimeError> {
            for (_, (code, metadata)) in std::iter::once(&*entry).chain(rest.iter()) {
                self.context
                    .thread_access()
                    .register_code(code, metadata.clone())?;
                registered += 1;
            }
            for (_, (code, _)) in std::iter::once(&mut *entry).chain(rest.iter_mut()) {
                seal_code(code)?;
            }
            for (_, (code, _)) in std::iter::once(&mut *entry).chain(rest.iter_mut()) {
                synchronize_code(code)?;
            }
            for (_, (code, _)) in std::iter::once(&mut *entry).chain(rest.iter_mut()) {
                activate_code(code)?;
            }
            for (_, (code, _)) in std::iter::once(&*entry).chain(rest.iter()) {
                activate_code_registry(code)?;
            }
            Ok(())
        })();

        if let Err(error) = publication {
            for (_, (code, _)) in std::iter::once(&*entry).chain(rest.iter()).take(registered) {
                let _ = self.context.thread_access().unregister_code(code);
            }
            return Err(error);
        }
        Ok(())
    }
}

impl crate::Runtime {
    pub(crate) fn with_evaluator_access<T>(
        &mut self,
        operation: impl FnOnce(&mut crate::Evaluation<'_>) -> Result<T, crate::RuntimeError>,
    ) -> Result<T, crate::RuntimeError> {
        self.context
            .set_condition_handler_invoker(crate::function_call::invoke_condition_handler);
        let evaluator = std::ptr::from_mut(self).cast();
        let previous_evaluator = self.context.replace_evaluator_runtime(evaluator);
        let previous_access = self
            .context
            .replace_evaluator_access(Some(Rc::clone(&self.access)));
        let mut evaluation = crate::Evaluation {
            context: &mut self.context,
            access: &self.access,
        };
        let mut result = operation(&mut evaluation);
        if previous_access.is_none()
            && let Err(error) = &mut result
        {
            crate::native_error::report_unhandled(&mut evaluation, error);
        }
        self.access
            .evaluator
            .clear_pending_undefined_function_condition();
        self.context.restore_evaluator_runtime(previous_evaluator);
        self.context.restore_evaluator_access(previous_access);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{EvaluatorService, NativeInvocation, Word};
    use ncl_object::ObjectError;
    use std::ptr::NonNull;

    #[test]
    fn evaluator_service_debug_reports_its_type() {
        let evaluator = EvaluatorService::new(Vec::new(), 0);

        assert_eq!(format!("{evaluator:?}"), "EvaluatorService { .. }");
    }

    #[test]
    fn native_make_closure_refuses_an_entry_without_a_code_object()
    -> Result<(), crate::RuntimeError> {
        let mut runtime = crate::Runtime::new()?;
        let mut invocation = NativeInvocation {
            object: &runtime.object,
            context: &mut runtime.context,
        };
        let thread = invocation.context.thread_access().as_non_null();
        let invocation_pointer = NonNull::from(&mut invocation).cast();
        let previous = ncl_sys::replace_native_context(thread, Some(invocation_pointer));
        let closure =
            crate::support::native_make_closure(thread, Word::fixnum(0), Word::from_bits(0x1000));
        let _ = ncl_sys::replace_native_context(thread, previous);

        assert_eq!(closure, Word::NIL);
        assert_eq!(runtime.context.take_pending(), Some(ObjectError::Layout));
        Ok(())
    }
}
