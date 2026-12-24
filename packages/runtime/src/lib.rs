//! Evaluation, compilation, loading, and registration orchestration.
use std::collections::BTreeMap;
use std::rc::Rc;
mod builtin_trampoline;
mod compile;
#[cfg(test)]
mod constant_tests;
#[cfg(test)]
mod constantly_tests;
mod constants;
mod direct;
#[cfg(test)]
mod direct_tests;
mod error;
mod eval_builtins;
mod evaluator;
mod evalwhen;
mod file_environment;
mod function_call;
mod invoke;
pub(crate) mod load;
mod local_macro;
mod macro_error;
#[cfg(test)]
mod makeclosure_tests;
mod native_error;
mod nonlocal;
mod optimization;
pub(crate) mod signal;
mod support;
#[cfg(test)]
mod tests_file_environment;
#[cfg(test)]
mod tests_function_call_drain;
mod time;
mod uninterned_symbols;
pub use error::RuntimeError;
use evaluator::EvaluatorService;
pub use function_call::RuntimeFunctionCaller;
pub use native_error::NativeCondition;
use ncl_compiler_front::{FormExpander, MacroRegistry, lower_toplevel_for_eval};
use ncl_object::{ObjectError, Runtime as ObjectRuntime, ThreadContext, Word};
use ncl_printer::{PrintOptions, StringSink, write};
pub use optimization::{OptimizationMode, RuntimeOptions};
use support::RuntimeMacroCaller;
/// A running NCL instance and its published native code.
#[derive(Debug)]
pub struct Runtime {
    options: RuntimeOptions,
    pub(crate) pass_runner: Option<optimization::StoredPassRunner>,
    /// Calls made without compiling, so tests can tell which path ran.
    #[cfg(test)]
    direct_calls: usize,
    context: ThreadContext,
    evaluator: EvaluatorService,

    /// The legacy test invocation references this handle; it shares service state.
    #[cfg(test)]
    entry_codes: EvaluatorService,

    object: Rc<ObjectRuntime>,
}
#[derive(Debug)]
pub(crate) struct PublishedFunction {
    pub(crate) entry: usize,
}
impl Runtime {
    /// Create a runtime and register the standard library exactly once.
    ///
    /// # Errors
    /// Returns an initialization error from the object or standard-library layers.
    pub fn new() -> Result<Self, RuntimeError> {
        Self::with_options(RuntimeOptions::default())
    }
    /// Create a runtime with explicit optimization options.
    ///
    /// # Errors
    /// Returns an initialization error from the object or standard-library layers.
    pub fn with_options(options: RuntimeOptions) -> Result<Self, RuntimeError> {
        let object = Rc::new(ObjectRuntime::new()?);
        let mut context = ThreadContext::new();
        context.register(&object)?;
        // Every builtin that `ncl_stdlib::register_all` is about to register
        // needs a real native `ENTRY` the moment it is created, so the
        // trampoline must be published and installed first.
        let (builtin_trampoline, undefined_function_stub) =
            builtin_trampoline::install(&object, &mut context)?;
        let undefined_function_stub_address = undefined_function_stub.address();
        ncl_object::register(&mut context, &object)?;
        ncl_stdlib::register_all(&mut context, &object)?;
        file_environment::register(&mut context, &object)?;
        time::register_builtins(&mut context, &object)?;
        eval_builtins::register(&mut context, &object)?;
        builtin_trampoline::install_arith_fast(&object)?;
        nonlocal::register_control_builtins(&mut context, &object)?;
        object.set_load_port(Box::new(load::RuntimeLoadPort));
        load::register_builtin(&mut context, &object)?;
        let evaluator = EvaluatorService::new(
            vec![builtin_trampoline, undefined_function_stub],
            undefined_function_stub_address,
        );
        let storage_condition = ncl_conditions::condition_from_lisp_error(
            &mut context,
            &object,
            ncl_object::LispError::Object(ObjectError::Storage(
                ncl_sys::StorageCondition::CapacityExceeded,
            )),
        )?;
        evaluator.set_storage_condition(ncl_object::HeapRootedWord::new(
            &context,
            storage_condition,
        )?);
        #[cfg(test)]
        let entry_codes = evaluator.clone();
        let runtime = Self {
            options: RuntimeOptions {
                opt_diagnostics: false,
                ..options
            },
            pass_runner: None,
            #[cfg(test)]
            direct_calls: 0,
            context,
            evaluator,
            #[cfg(test)]
            entry_codes,
            object,
        };
        runtime.install_standard_functions(options)
    }
    fn install_standard_functions(mut self, options: RuntimeOptions) -> Result<Self, RuntimeError> {
        let function = self.eval(include_str!("../../lib/macros/lisp/functions.lisp"))?;
        self.object
            .define_function(&mut self.context, "COMMON-LISP", "CONSTANTLY", function)?;
        for source in [
            include_str!("../../lib/macros/lisp/define-modify-macro.lisp"),
            include_str!("../../lib/macros/lisp/print-unreadable-object.lisp"),
            include_str!("../../lib/sequences/lisp/make-sequence.lisp"),
        ] {
            self.eval(source)?;
        }
        self.context.set_values(&[]);
        let _ = self.context.set_multiple_value_area(&[]);
        self.options = options;
        Ok(self)
    }
    /// Enables or disables collection before each allocation.
    pub const fn set_gc_stress(&mut self, on: bool) {
        self.context.set_gc_stress(on);
    }
    /// Enables or disables strict forwarding checks.
    pub fn set_strict_forwarding(&self, on: bool) {
        self.context.set_strict_forwarding(on);
    }
    /// Evaluate source by compiling it to native code and invoking the entry.
    ///
    /// # Errors
    /// Returns a reader, front-end, lowering, or native publication error.
    pub fn eval(&mut self, source: &str) -> Result<Word, RuntimeError> {
        self.with_evaluator_access(|runtime| load::source_forms(runtime, source))
    }
    /// Compile and execute a source string through the native pipeline.
    ///
    /// # Errors
    /// Returns reader, front-end, lowering, or native execution errors.
    pub fn compile(&mut self, source: &str) -> Result<Word, RuntimeError> {
        self.with_evaluator_access(|runtime| compile::source(runtime, source))
    }
    /// Compile and execute all forms in a source file.
    ///
    /// # Errors
    /// Returns a file, reader, front-end, lowering, or native execution error.
    pub fn compile_file(
        &mut self,
        path: impl AsRef<std::path::Path>,
    ) -> Result<Word, RuntimeError> {
        let path = path.as_ref();
        let pathname = file_environment::absolute_path(path)?;
        let truename = std::fs::canonicalize(&pathname).map_err(|error| RuntimeError::Io {
            path: pathname.display().to_string(),
            error,
        })?;
        self.with_evaluator_access(|runtime| {
            file_environment::enter_compile_file(runtime, &pathname, &truename)?;
            let compiled = compile::file(runtime, &pathname);
            let restored = runtime.context.leave_progv().map_err(RuntimeError::from);
            match (compiled, restored) {
                (Err(error), _) | (Ok(_), Err(error)) => Err(error),
                (Ok(value), Ok(())) => Ok(value),
            }
        })
    }
    /// Load and execute all forms in a source string.
    ///
    /// # Errors
    /// Returns reader, front-end, lowering, or native execution errors.
    pub fn load(&mut self, source: &str) -> Result<Word, RuntimeError> {
        self.eval(source)
    }
    /// Load and execute all forms in a source file.
    ///
    /// # Errors
    /// Returns a file, reader, front-end, lowering, or native execution error.
    pub fn load_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<Word, RuntimeError> {
        self.with_evaluator_access(|runtime| load::file(runtime, path.as_ref()))
    }
    pub(crate) fn eval_form(&mut self, form: Word) -> Result<Word, RuntimeError> {
        self.eval_form_with_values(form).map(|(value, _)| value)
    }
    pub(crate) fn eval_form_with_values(
        &mut self,
        form: Word,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        self.compile_form_with_values(form)
    }
    pub(crate) fn pending_undefined_function_condition(&self) -> Option<Word> {
        self.evaluator.pending_undefined_function_condition()
    }
    fn clear_pending_undefined_function_condition(&self) {
        self.evaluator.clear_pending_undefined_function_condition();
    }
    /// Expand `form`. The literals hold the objects it met that have an
    /// identity, so that code refers to those objects rather than to copies.
    fn expand_form(
        &mut self,
        form: Word,
    ) -> Result<(ncl_compiler_front::ast::Expr, direct::SharedLiterals), RuntimeError> {
        self.with_expander(|expander| {
            let expr = expander.expand(form)?;
            let symbols = expander.uninterned_symbols().collect::<Vec<_>>();
            let objects = expander.literal_objects().collect::<Vec<_>>();
            let mut literals = direct::SharedLiterals::default();
            for (identity, symbol) in symbols {
                let symbol = ncl_object::HeapRootedWord::new(expander.ctx(), symbol)?;
                literals.uninterned_symbols.insert(identity, symbol);
            }
            for (identity, object) in objects {
                let object = ncl_object::HeapRootedWord::new(expander.ctx(), object)?;
                literals.literal_objects.insert(identity, object);
            }
            Ok((expr, literals))
        })
    }
    pub(crate) fn expand_global_macros(&mut self, form: Word) -> Result<Word, RuntimeError> {
        self.with_expander(|expander| expander.expand_global_macros(form))
    }
    fn with_expander<T>(
        &mut self,
        expand: impl FnOnce(&mut FormExpander<'_>) -> Result<T, ncl_compiler_front::FrontError>,
    ) -> Result<T, RuntimeError> {
        let registry = MacroRegistry::new();
        let mut caller = RuntimeMacroCaller::new(self.evaluator.clone());
        let mut expander = FormExpander::new(&mut self.context, &self.object, &registry);
        expander.set_caller(&mut caller);
        expand(&mut expander).map_err(|error| {
            if matches!(error, ncl_compiler_front::FrontError::MacroExpansion { .. }) {
                let mut pending = self.evaluator.pending_undefined_function_condition_mut();
                match native_error::pending_object_error(
                    &mut self.context,
                    ObjectError::TypeError,
                    &mut pending,
                ) {
                    Ok(error @ RuntimeError::PendingCondition { .. }) => return error,
                    Err(error) => return error.into(),
                    _ => {}
                }
            }
            error.into()
        })
    }
    fn compile_form_with_values(&mut self, form: Word) -> Result<(Word, Vec<Word>), RuntimeError> {
        let (expr, mut literals) = self.expand_form(form)?;
        self.compile_expr(&expr, &mut literals)
    }
    fn compile_expr(
        &mut self,
        expr: &ncl_compiler_front::ast::Expr,
        literals: &mut direct::SharedLiterals,
    ) -> Result<(Word, Vec<Word>), RuntimeError> {
        let form = self.compile_form(expr, literals)?;
        let result = self.run_compiled(&form);
        self.keep_code(form);
        result
    }
    /// Compile and publish a form without running it.
    fn compile_form(
        &mut self,
        expr: &ncl_compiler_front::ast::Expr,
        literals: &mut direct::SharedLiterals,
    ) -> Result<invoke::CompiledForm, RuntimeError> {
        let lowered = lower_toplevel_for_eval(expr)?;
        let mut module = ncl_opt::Module {
            functions: std::iter::once(lowered.entry)
                .chain(lowered.nested)
                .collect(),
        };
        let options = self.options;
        let mut default_runner = optimization::default_pass_runner(options);
        let pass_runner: &mut optimization::PassRunner = match self.pass_runner.as_mut() {
            Some(runner) => runner.0.as_mut(),
            None => &mut default_runner,
        };
        optimization::verify_and_optimize(&mut module, options, pass_runner)?;
        let constant_indices = evaluator::prepare_type_error_constants(&mut module);
        let (entry, nested_functions) = module.functions.split_first().ok_or_else(|| {
            RuntimeError::Native("optimization removed entry function".to_owned())
        })?;
        let entry_native =
            self.compile_native(entry, constant_indices.first().copied().flatten())?;
        let mut compiled = Vec::with_capacity(nested_functions.len());
        for (function, &index) in nested_functions.iter().zip(constant_indices.iter().skip(1)) {
            compiled.push((function, self.compile_native(function, index)?));
        }
        let mut pending_functions = BTreeMap::new();
        let entry_address = entry_native.entry_address()?;
        pending_functions.insert(
            entry.id.0,
            PublishedFunction {
                entry: entry_address,
            },
        );
        let mut nested_addresses = Vec::with_capacity(compiled.len());
        for (function, native) in &compiled {
            let address = native.entry_address()?;
            pending_functions.insert(function.id.0, PublishedFunction { entry: address });
            nested_addresses.push(address);
        }
        let mut pending_entry_codes = Vec::with_capacity(module.functions.len());
        let mut function_roots = Vec::with_capacity(module.functions.len());
        for ((function, native), &entry) in compiled.iter().zip(&nested_addresses) {
            let (function_object, entry_code) = self.make_function_object(
                function,
                native,
                &pending_functions,
                &mut literals.uninterned_symbols,
                &mut literals.literal_objects,
            )?;
            function_roots.push(function_object);
            pending_entry_codes.push((entry, entry_code));
        }
        let (entry_function, entry_constants) = self.make_function_object(
            entry,
            &entry_native,
            &pending_functions,
            &mut literals.uninterned_symbols,
            &mut literals.literal_objects,
        )?;
        let function = ncl_object::HeapRootedWord::new(&self.context, entry_function.get())?;
        function_roots.push(entry_function);
        let mut published_entry = (entry, entry_native.into_metadata()?);
        let mut published = compiled
            .into_iter()
            .map(|(function, native)| native.into_metadata().map(|metadata| (function, metadata)))
            .collect::<Result<Vec<_>, _>>()?;
        self.publish_native_with_entry(&mut published_entry, &mut published)?;
        self.evaluator
            .state
            .functions
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(pending_functions);
        for function in function_roots {
            self.evaluator
                .root_function(&self.context, function.get())?;
        }
        pending_entry_codes.push((entry_address, entry_constants));
        for (entry, code) in pending_entry_codes {
            self.evaluator
                .root_entry_code(&self.context, entry, code.get())?;
        }
        let (code, metadata) = published_entry.1;
        Ok(invoke::CompiledForm {
            code,
            metadata,
            function,
            nested: published.into_iter().map(|(_, (code, _))| code).collect(),
        })
    }
    /// Format a result for the command-line frontend.
    pub fn format_result(&mut self, value: Word) -> String {
        if value == Word::TRUE {
            return "T".to_owned();
        }
        if let Some(number) = value.as_fixnum() {
            return number.to_string();
        }
        let mut sink = StringSink::new();
        let options = PrintOptions::new().with_readably(true);
        if write(&mut self.context, &self.object, value, &mut sink, &options).is_ok() {
            sink.into_string()
        } else {
            format!("0x{:x}", value.bits())
        }
    }
    /// Create a function caller that can invoke this runtime's published code.
    #[must_use]
    pub const fn function_caller(&self) -> RuntimeFunctionCaller {
        RuntimeFunctionCaller
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.evaluator.clear_roots();
    }
}
#[cfg(test)]
#[path = "tests/condition_conversion.rs"]
mod condition_conversion_tests;
#[cfg(test)]
mod tests_runtime;
#[cfg(test)]
mod tests_uninterned_symbols;

#[cfg(test)]
mod allocation_failure_tests;
#[cfg(test)]
mod macro_condition_tests;
