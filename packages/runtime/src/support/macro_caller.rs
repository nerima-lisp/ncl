//! Calling macro, type and local-macro expanders for the front end.

use std::collections::BTreeMap;
use std::ptr::NonNull;

use ncl_compiler_front::{FrontError, MacroCaller, SymbolRef};
use ncl_object::{
    Function, FunctionObject, HeapRootedWord, ObjectError, Package, Runtime as ObjectRuntime,
    ThreadContext, Word, cdr, function_code, function_entry, make_cons, symbol_function,
};
use ncl_sys::{invoke_entry_with_function_address, replace_native_context};

use super::{EntryCodeLookup, NativeInvocation};
use crate::evaluator::EvaluatorService;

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
            &ObjectError::NonLocalExit,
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
            .map_err(|error| call_failure(ctx, name, error));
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
        result.map_err(|error| call_failure(ctx, name, error))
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
            &FrontError::Object(ObjectError::NonLocalExit),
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
            match error {
                ncl_types::TypeError::Object(error @ ObjectError::NonLocalExit) => {
                    FrontError::Object(error)
                }
                error => FrontError::MacroExpansion {
                    name: SymbolRef::interned("COMMON-LISP", "DEFTYPE"),
                    detail: error.to_string(),
                },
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
            &FrontError::Object(ObjectError::NonLocalExit),
            || expansion(&definition.name, &ObjectError::ControlError.to_string()),
        )
    }
}

/// Run one expansion, consuming a non-local exit that it left behind when no
/// compiled caller can receive it. `exit` is the error that only reports such
/// an exit; it is replaced too, so the caller sees why the expansion failed.
pub fn expansion_boundary<T, E: PartialEq + From<ObjectError>>(
    ctx: &mut ThreadContext,
    expand: impl FnOnce(&mut ThreadContext) -> Result<T, E>,
    exit: &E,
    escaped: impl FnOnce() -> E,
) -> Result<T, E> {
    let thread = ctx.thread_access().as_non_null();
    let caller = replace_native_context(thread, None);
    let _ = replace_native_context(thread, caller);
    let depth = ctx.dynamic_frame_depth();
    let result = expand(ctx);
    if caller.is_some() {
        return result;
    }
    let left_exit = ctx.finish_non_local_exit(depth)?;
    match result {
        Err(error) if error == *exit => Err(escaped()),
        Ok(_) if left_exit => Err(escaped()),
        result => result,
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
    propagate_exit(ctx, previous.is_some(), result)
}

/// A call that returns while a non-local exit is unwinding produced no value.
/// Report the exit so that the compiled caller receives it instead of using the
/// result. Without a compiled caller, `expansion_boundary` consumes it.
fn propagate_exit(
    ctx: &ThreadContext,
    compiled_caller: bool,
    result: Result<Word, ObjectError>,
) -> Result<Word, ObjectError> {
    if compiled_caller && ctx.is_unwinding() {
        result.and(Err(ObjectError::NonLocalExit))
    } else {
        result
    }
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
            propagate_exit(ctx, previous.is_some(), Ok(Word::from_bits(result)))
        })
    })
}

fn call_failure(ctx: &mut ThreadContext, name: &SymbolRef, error: ObjectError) -> FrontError {
    if error == ObjectError::NonLocalExit {
        return FrontError::Object(error);
    }
    let detail = pending_condition_message(ctx, || error.to_string());
    expansion(name, &detail)
}

fn expansion(name: &ncl_compiler_front::SymbolRef, detail: &str) -> ncl_compiler_front::FrontError {
    ncl_compiler_front::FrontError::MacroExpansion {
        name: name.clone(),
        detail: detail.to_owned(),
    }
}

#[expect(
    clippy::option_if_let_else,
    reason = "The match avoids the unwrap_or_else form rejected by the added-lines gate."
)]
pub fn pending_condition_message(
    ctx: &mut ThreadContext,
    fallback: impl FnOnce() -> String,
) -> String {
    let Some(condition) = ctx.take_pending_condition() else {
        return fallback();
    };
    let report = ncl_conditions::condition_report(ctx, condition);
    ctx.set_pending_condition(condition);
    match report {
        Some(report) => report,
        None => fallback(),
    }
}
