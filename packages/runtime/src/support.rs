use std::collections::BTreeMap;
use std::ptr::NonNull;

use ncl_codegen::{AbiError, RuntimeAbi, RuntimeFunction};
use ncl_compiler_front::{FrontError, MacroCaller, SymbolRef};
use ncl_object::{
    BuiltinIdentifier, CodeObject, Function, FunctionObject, HeapRootedWord, ObjectError, Package,
    Runtime as ObjectRuntime, ThreadContext, Word, cdr, function_code, function_entry,
    make_closure, make_cons, make_value_cell, symbol_function,
};
use ncl_sys::{Thread, invoke_entry_with_function_address, replace_native_context, thread_layout};

#[cfg(test)]
use ncl_sys::StorageCondition;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{PublishedFunction, RuntimeError};

pub use crate::evaluator::EntryCodeLookup;
use crate::evaluator::EvaluatorService;
pub use crate::evaluator::NativeInvocation;
mod write_barrier;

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
    pub(crate) functions: &'a BTreeMap<u32, PublishedFunction>,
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
        let id = name
            .as_str()
            .strip_prefix("function-entry:")?
            .parse()
            .ok()?;
        let function = self.functions.get(&id)?;
        i64::try_from(function.entry).ok()
    }
}

#[cfg(test)]
#[path = "support/builtin_error_tests.rs"]
mod builtin_error_tests;

#[cfg(test)]
#[path = "support/native_abi_tests.rs"]
mod native_abi_tests;

pub struct RuntimeMacroCaller {
    evaluator: EvaluatorService,
    entry_codes: BTreeMap<usize, (Box<Word>, ncl_sys::RootToken)>, // check-added-lines: allow(word-table) empty compatibility map for unchanged local_macro calls
}

impl RuntimeMacroCaller {
    pub(crate) const fn new(evaluator: EvaluatorService) -> Self {
        Self {
            evaluator,
            entry_codes: BTreeMap::new(),
        }
    }
}

impl ncl_types::DeftypeExpanderCaller for RuntimeMacroCaller {
    fn call_expander(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &ObjectRuntime,
        function: Word,
        whole_form: Word,
    ) -> Result<Word, ObjectError> {
        let function = FunctionObject::try_from(function)?;
        expansion_boundary(
            ctx,
            |ctx| call_macro_function(ctx, runtime, function, &[whole_form], &self.evaluator),
            || ObjectError::ControlError,
        )
    }
}

impl RuntimeMacroCaller {
    fn expand_macro(
        &self,
        ctx: &mut ThreadContext,
        runtime: &ObjectRuntime,
        name: &ncl_compiler_front::SymbolRef,
        form: Word,
        environment: Word,
    ) -> Result<Word, ncl_compiler_front::FrontError> {
        let (form_root, environment) = HeapRootedWord::new(ctx, form)
            .and_then(|form| {
                HeapRootedWord::new(ctx, environment).map(|environment| (form, environment))
            })
            .map_err(|error| expansion(name, &error.to_string()))?;
        let package = name
            .package_name()
            .ok_or_else(|| expansion(name, "uninterned macro has no function cell"))?;
        let package_word = runtime
            .find_package(ctx, package)
            .ok_or_else(|| expansion(name, "macro package is not present"))?;
        let (symbol, _) = Package::from_word(package_word)
            .intern(ctx, runtime, &name.name)
            .map_err(|error| expansion(name, &error.to_string()))?;
        let function = symbol_function(ctx, symbol).map_err(|e| expansion(name, &e.to_string()))?;
        let function_root = HeapRootedWord::new(ctx, function)
            .map_err(|error| expansion(name, &error.to_string()))?;
        let form = if name.package_name() == Some("COMMON-LISP") {
            let package = runtime
                .find_package(ctx, "COMMON-LISP")
                .ok_or_else(|| expansion(name, "macro package is not present"))?;
            let (head, _) = Package::from_word(package)
                .intern(ctx, runtime, &name.name)
                .map_err(|error| expansion(name, &error.to_string()))?;
            let tail =
                cdr(ctx, form_root.get()).map_err(|error| expansion(name, &error.to_string()))?;
            ncl_object::with_roots(ctx, &[head, tail], |ctx, roots| {
                make_cons(
                    ctx,
                    runtime,
                    **roots.first().ok_or(ObjectError::Layout)?,
                    **roots.get(1).ok_or(ObjectError::Layout)?,
                )
            })
            .map_err(|error| expansion(name, &error.to_string()))?
        } else {
            form_root.get()
        };
        let report_error = |error: ObjectError| expansion(name, &error.to_string());
        let function = FunctionObject::try_from(function_root.get()).map_err(&report_error)?;
        if runtime.builtin_descriptor(ctx, function).is_some() {
            return call_builtin_natively(
                ctx,
                runtime,
                function,
                &[form, environment.get()],
                &self.evaluator,
            )
                .map_err(|error| {
                    let detail = pending_condition_message(ctx, || error.to_string());
                    expansion(name, &detail)
                });
        }
        // A compiled macro function takes the whole call form and the
        // environment object. `defmacro` (see `ncl-lib-macros::defining`)
        // compiles the macro lambda list into a two-argument lambda that
        // destructures `(cdr whole)` itself, so it can support `&whole`,
        // `&environment`, `&body`, and nested patterns without help from
        // the front end's ordinary-lambda-list lowering. Passing two
        // register arguments also avoids the register/rest-pointer marshalling
        // in `call_macro_function` for arbitrarily wide argument lists,
        // which is what a `&rest`/`&body` macro previously could trip
        // non-deterministically under GC pressure.
        let result = call_macro_function(
            ctx,
            runtime,
            function,
            &[form, environment.get()],
            &self.evaluator,
        );
        result.map_err(|error| {
            let detail = pending_condition_message(ctx, || error.to_string());
            expansion(name, &detail)
        })
    }
}

impl MacroCaller for RuntimeMacroCaller {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &ObjectRuntime,
        name: &ncl_compiler_front::SymbolRef,
        form: Word,
        environment: Word,
    ) -> Result<Word, ncl_compiler_front::FrontError> {
        expansion_boundary(
            ctx,
            |ctx| self.expand_macro(ctx, runtime, name, form, environment),
            || expansion(name, &ObjectError::ControlError.to_string()),
        )
    }

    fn expand_type_specifier(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &ObjectRuntime,
        specifier: Word,
    ) -> Result<Word, FrontError> {
        ncl_types::expand_deftype_specifier_with(ctx, runtime, specifier, self).map_err(|error| {
            FrontError::MacroExpansion {
                name: SymbolRef::interned("COMMON-LISP", "DEFTYPE"),
                detail: error.to_string(),
            }
        })
    }

    fn call_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &ObjectRuntime,
        definition: &ncl_compiler_front::ast::LocalMacro,
        form: Word,
        environment: Word,
    ) -> Result<Word, ncl_compiler_front::FrontError> {
        expansion_boundary(
            ctx,
            |ctx| {
                crate::local_macro::call_local_macro(
                    ctx,
                    runtime,
                    &self.entry_codes,
                    definition,
                    form,
                    environment,
                )
            },
            || expansion(&definition.name, &ObjectError::ControlError.to_string()),
        )
    }
}

/// Run one expansion, consuming a non-local exit that it left behind when no
/// compiled caller can receive it.
fn expansion_boundary<T, E>(
    ctx: &mut ThreadContext,
    expand: impl FnOnce(&mut ThreadContext) -> Result<T, E>,
    escaped: impl FnOnce() -> E,
) -> Result<T, E> {
    let thread = ctx.thread_access().as_non_null();
    let caller = replace_native_context(thread, None);
    let _ = replace_native_context(thread, caller);
    let result = expand(ctx);
    if caller.is_none() && ctx.take_non_local_exit() {
        result.and_then(|_| Err(escaped()))
    } else {
        result
    }
}

/// Call a builtin with the native context that any compiled code it calls
/// back into needs to signal conditions.
pub fn call_builtin_natively(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    function: FunctionObject,
    arguments: &[Word],
    entry_codes: &dyn EntryCodeLookup,
) -> Result<Word, ObjectError> {
    let code = function_code(ctx, Function::from_word(function.as_word()))?;
    let thread = ctx.thread_access().as_non_null();
    let mut invocation = NativeInvocation {
        object: runtime,
        context: ctx,
        code,
        entry_codes,
    };
    let previous = replace_native_context(thread, Some(NonNull::from(&mut invocation).cast()));
    let result = runtime.call_builtin(invocation.context, function, arguments);
    let _ = replace_native_context(thread, previous);
    result
}

pub fn call_macro_function(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    function: FunctionObject,
    arguments: &[Word],
    entry_codes: &dyn EntryCodeLookup,
) -> Result<Word, ObjectError> {
    ctx.validate_forwarding(function.as_word())?;
    let mut function_word = function.as_word();
    ncl_object::with_root(ctx, &mut function_word, |ctx, root| {
        let function_word = root.get();
        ncl_object::with_rooted_slice(ctx, arguments, |ctx, rooted| {
            let entry = function_entry(ctx, Function::from_word(function_word))?;
            if entry == 0 {
                return Err(ObjectError::Layout);
            }
            let code = function_code(ctx, Function::from_word(function_word))?;
            let mut registers = [0_u64; 4];
            for (register, argument) in rooted.iter().take(4).enumerate() {
                let slot = registers.get_mut(register).ok_or(ObjectError::Layout)?;
                *slot = argument.bits();
            }
            let argument_count =
                Word::fixnum(i64::try_from(rooted.len()).map_err(|_| ObjectError::Layout)?).bits();
            let rest = rooted
                .get_mut(4..)
                .filter(|rest| !rest.is_empty())
                .map_or(Ok(0), |rest| {
                    u64::try_from(rest.as_mut_ptr().addr()).map_err(|_| ObjectError::Layout)
                })?;
            let thread = ctx.thread_access().as_non_null();
            let mut native_context = NativeInvocation {
                object: runtime,
                context: ctx,
                code,
                entry_codes,
            };
            let previous =
                replace_native_context(thread, Some(NonNull::from(&mut native_context).cast()));
            let (result, _) = invoke_entry_with_function_address(
                entry,
                thread.as_ptr(),
                function_word.bits(),
                argument_count,
                registers,
                rest,
            );
            let _restored_context = replace_native_context(thread, previous);
            let pending_errors = ctx.take_pending_runtime_errors();
            if pending_errors.native.is_some() {
                return Err(ObjectError::Layout);
            }
            if let Some(error) = pending_errors.lisp
                && let Some(converter) = runtime.lisp_error_converter()
            {
                let converted = converter(ctx, runtime, error);
                let converted_errors = ctx.take_pending_runtime_errors();
                let condition = converted?;
                ctx.set_pending_condition(condition);
                if converted_errors.native.is_some() {
                    return Err(ObjectError::Layout);
                }
                if let Some(error) = converted_errors.object {
                    return Err(error);
                }
            }
            if let Some(error) = pending_errors.object {
                return Err(error);
            }
            Ok(Word::from_bits(result))
        })
    })
}

fn expansion(name: &ncl_compiler_front::SymbolRef, detail: &str) -> ncl_compiler_front::FrontError {
    ncl_compiler_front::FrontError::MacroExpansion {
        name: name.clone(),
        detail: detail.to_owned(),
    }
}

fn pending_condition_message(ctx: &mut ThreadContext, fallback: impl FnOnce() -> String) -> String {
    let Some(condition) = ctx.take_pending_condition() else {
        return fallback();
    };
    let report = ncl_conditions::condition_report(ctx, condition);
    ctx.set_pending_condition(condition);
    report.unwrap_or_else(fallback)
}

pub extern "C" fn native_make_closure(
    thread: NonNull<Thread>,
    capture_count: Word,
    entry: Word,
) -> Word {
    ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let evaluator_access = invocation.evaluator_access();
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
        // A closure over a separately-published top-level function must
        // carry *that* function's own CODE object (and constants table),
        // not the caller's. Only fall back to the caller's CODE object for
        // a nested lambda that was compiled as part of the same function
        // (and therefore shares its constants table).
        let code_word = evaluator_access
            .as_ref()
            .and_then(|access| access.evaluator.entry_code(entry))
            .or_else(|| invocation.entry_codes.code_object_word(entry));
        let code = code_word.map_or(invocation.code, CodeObject::from_word);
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
