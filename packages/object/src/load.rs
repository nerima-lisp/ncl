use crate::hash_table::string_equal;
use crate::{BuiltinArgs, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Evaluation service used by evaluator-dependent builtins.
pub trait LoadPort: Send + Sync + std::fmt::Debug {
    /// Load the pathname represented by the builtin arguments.
    ///
    /// # Errors
    ///
    /// Returns an object-layer error when the pathname or load options are invalid.
    fn load(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        args: &BuiltinArgs<'_>,
        values: &mut MultipleValues,
    ) -> Result<Word, ObjectError>;

    /// Evaluate the definitions of the `NCL-GRAY` package.
    ///
    /// # Errors
    ///
    /// Returns an object-layer error when a definition cannot be evaluated.
    fn load_gray_protocol(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<(), ObjectError>;
}

impl Runtime {
    /// Install the evaluator service used by the Common Lisp `LOAD` builtin and by the first
    /// use of the `NCL-GRAY` package.
    pub fn set_load_port(&self, port: Box<dyn LoadPort>) {
        *self
            .load_port
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(port.into());
        self.gray_protocol_unloaded.store(true, Ordering::Release);
    }

    fn installed_load_port(&self) -> Result<Arc<dyn LoadPort>, ObjectError> {
        self.load_port
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(ObjectError::Layout)
    }

    /// Dispatch a load request to the installed evaluator service.
    ///
    /// # Errors
    ///
    /// Returns `Layout` when no evaluator service is installed.
    pub fn load_port(
        &self,
        ctx: &mut ThreadContext,
        args: &BuiltinArgs<'_>,
        values: &mut MultipleValues,
    ) -> Result<Word, ObjectError> {
        self.installed_load_port()?.load(ctx, self, args, values)
    }

    /// Whether an evaluator service is installed and has not evaluated `NCL-GRAY` yet.
    ///
    /// No Gray stream class exists while this is true, so no object is a Gray stream.
    #[must_use]
    pub fn gray_protocol_unloaded(&self) -> bool {
        self.gray_protocol_unloaded.load(Ordering::Acquire)
    }

    /// Whether `package` is `NCL-GRAY` and its definitions are not evaluated yet.
    ///
    /// A caller that is about to read or change the symbols of `package` must call
    /// [`Self::load_gray_protocol`] first when this returns true.
    ///
    /// # Errors
    ///
    /// Returns a layout error when `package` is not a package object.
    pub fn awaits_gray_protocol(
        &self,
        ctx: &ThreadContext,
        package: Package,
    ) -> Result<bool, ObjectError> {
        Ok(self.gray_protocol_unloaded() && string_equal(ctx, package.name(ctx)?, "NCL-GRAY"))
    }

    /// Evaluate the `NCL-GRAY` definitions unless they are loaded, being loaded, or no
    /// evaluation is active in `ctx`.
    ///
    /// The evaluation can collect: the caller must root every word it uses afterwards. A failed
    /// evaluation leaves the definitions unloaded, so the next use tries again.
    ///
    /// # Errors
    ///
    /// Returns the error of the definition that could not be evaluated.
    pub fn load_gray_protocol(&self, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
        if ctx.evaluator_runtime().is_none() || !self.gray_protocol_unloaded() {
            return Ok(());
        }
        let port = self.installed_load_port()?;
        // The definitions name NCL-GRAY themselves, so the flag drops before they are read.
        if !self.gray_protocol_unloaded.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let loaded = port.load_gray_protocol(ctx, self);
        if loaded.is_err() {
            self.gray_protocol_unloaded.store(true, Ordering::Release);
        }
        loaded
    }
}

#[cfg(test)]
#[path = "tests_gray_protocol.rs"]
mod tests;
