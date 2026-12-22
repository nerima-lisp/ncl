#![expect(
    missing_docs,
    clippy::missing_errors_doc,
    reason = "macro expansion helpers are exposed through Lisp forms and return shared ObjectError values mapped at the evaluator boundary"
)]

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};
pub use ncl_object::{PlaceExpander, SetfExpansion};

/// Borrowed handle for the place registry owned by one runtime.
#[derive(Clone, Copy, Debug)]
pub struct PlaceRegistry<'runtime> {
    runtime: &'runtime Runtime,
    environment: Option<&'runtime HeapRootedWord>,
}

impl<'runtime> PlaceRegistry<'runtime> {
    #[must_use]
    pub const fn new(runtime: &'runtime Runtime) -> Self {
        Self {
            runtime,
            environment: None,
        }
    }

    /// Expand places in the lexical environment object `environment`.
    #[must_use]
    pub const fn with_environment(self, environment: &'runtime HeapRootedWord) -> Self {
        Self {
            environment: Some(environment),
            ..self
        }
    }

    pub(crate) fn environment(self) -> Word {
        self.environment.map_or(Word::NIL, HeapRootedWord::get)
    }

    /// Register a compound-place expander in `runtime`.
    pub fn define(
        &self,
        ctx: &ThreadContext,
        operator: Word,
        expander: PlaceExpander,
    ) -> Result<(), ObjectError> {
        self.runtime
            .register_place_expander(ctx, operator, expander)
    }

    /// Read an expander. The runtime lock is released before callers invoke it.
    pub fn get(
        &self,
        ctx: &ThreadContext,
        operator: Word,
    ) -> Result<Option<PlaceExpander>, ObjectError> {
        self.runtime.place_expander(ctx, operator)
    }

    pub(crate) fn belongs_to(self, runtime: &Runtime) -> bool {
        std::ptr::eq(self.runtime, runtime)
    }
}

/// Register a compound-place expander for one runtime.
pub fn register_place(
    ctx: &ThreadContext,
    runtime: &Runtime,
    operator: Word,
    expander: PlaceExpander,
) -> Result<(), ObjectError> {
    PlaceRegistry::new(runtime).define(ctx, operator, expander)
}
