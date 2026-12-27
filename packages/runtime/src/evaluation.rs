use std::cell::{Cell, RefCell};

use ncl_object::ThreadContext;

use crate::evaluator::EvaluatorAccess;
use crate::optimization::{self, StoredPassRunner};
use crate::{RuntimeError, RuntimeOptions};

pub struct Evaluation<'a> {
    pub(crate) context: &'a mut ThreadContext,
    pub(crate) access: &'a EvaluatorAccess,
}

#[derive(Debug)]
pub struct CompilationState {
    options: Cell<RuntimeOptions>,
    pass_runner: RefCell<Option<StoredPassRunner>>,
    deferred_error: Cell<bool>,
    #[cfg(test)]
    direct_calls: Cell<usize>,
}

impl CompilationState {
    pub(crate) const fn new(options: RuntimeOptions) -> Self {
        Self {
            options: Cell::new(options),
            pass_runner: RefCell::new(None),
            deferred_error: Cell::new(false),
            #[cfg(test)]
            direct_calls: Cell::new(0),
        }
    }

    pub(crate) fn set_options(&self, options: RuntimeOptions) {
        self.options.set(options);
    }

    #[cfg(test)]
    pub(crate) const fn options(&self) -> RuntimeOptions {
        self.options.get()
    }

    pub(crate) fn set_pass_runner(&self, runner: StoredPassRunner) {
        self.pass_runner.replace(Some(runner));
    }

    pub(crate) fn has_pass_runner(&self) -> bool {
        self.pass_runner.borrow().is_some()
    }

    pub(crate) const fn replace_deferred_error(&self, value: bool) -> bool {
        self.deferred_error.replace(value)
    }

    pub(crate) fn record_deferred_error(&self) {
        self.deferred_error.set(true);
    }

    #[cfg(test)]
    pub(crate) fn record_direct_call(&self) {
        self.direct_calls.set(self.direct_calls.get() + 1);
    }

    #[cfg(test)]
    pub(crate) const fn direct_calls(&self) -> usize {
        self.direct_calls.get()
    }

    pub(crate) fn optimize(&self, module: &mut ncl_opt::Module) -> Result<(), RuntimeError> {
        let options = self.options.get();
        let mut default_runner = optimization::default_pass_runner(options);
        let mut stored = self.pass_runner.borrow_mut();
        let runner: &mut optimization::PassRunner = match stored.as_mut() {
            Some(runner) => runner.0.as_mut(),
            None => &mut default_runner,
        };
        optimization::verify_and_optimize(module, options, runner)
    }

    pub(crate) fn use_built_in_passes(&self) -> BuiltInPasses<'_> {
        let options = self.options.get();
        self.options.set(RuntimeOptions {
            opt_diagnostics: false,
            ..options
        });
        BuiltInPasses {
            state: self,
            options,
            pass_runner: self.pass_runner.take(),
        }
    }
}

pub struct BuiltInPasses<'a> {
    state: &'a CompilationState,
    options: RuntimeOptions,
    pass_runner: Option<StoredPassRunner>,
}

impl Drop for BuiltInPasses<'_> {
    fn drop(&mut self) {
        self.state.options.set(self.options);
        self.state.pass_runner.replace(self.pass_runner.take());
    }
}
