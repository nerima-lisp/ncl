//! What `*print-readably*` changes in the other options.

use super::PrintOptions;

impl PrintOptions {
    /// The options that take effect: readable output overrides every variable
    /// that would make it unreadable (CLHS `*print-readably*`).
    #[must_use]
    pub(crate) const fn effective(self) -> Self {
        if !self.readably() {
            return self;
        }
        self.with_escape(true)
            .with_array(true)
            .with_gensym(true)
            .with_length(None)
            .with_level(None)
            .with_vector_length(None)
    }
}
