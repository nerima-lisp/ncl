//! Constant objects: which literals are copied and which are held themselves.

use ncl_object::{HeapRootedWord, ObjectRef, Word};

use super::FormExpander;
use crate::ast::Expr;
use crate::error::FrontError;
use crate::form;
use crate::literal::Literal;

impl FormExpander<'_> {
    /// Make `quote` and self-evaluating objects refer to the very object
    /// written, as `eval` and `compile` require. The caller must then take the
    /// objects with [`Self::take_objects`].
    pub const fn hold_constants(&mut self) {
        self.uninterned.holds_constants = true;
    }

    /// Expand `form` with self-contained constants, for an expansion that
    /// code compiled without this expansion's objects may reuse.
    pub(crate) fn expand_by_value(&mut self, form: Word) -> Result<Expr, FrontError> {
        let holds = std::mem::replace(&mut self.uninterned.holds_constants, false);
        let expansion = self.expand(form);
        self.uninterned.holds_constants = holds;
        expansion
    }

    /// Convert the object of a constant form into a [`Literal`].
    pub(crate) fn constant(&mut self, word: Word) -> Result<Literal, FrontError> {
        if self.uninterned.holds_constants
            && matches!(
                form::classify_form(self.ctx, word),
                ObjectRef::Cons(_)
                    | ObjectRef::String(_)
                    | ObjectRef::SimpleVector(_)
                    | ObjectRef::SpecializedArray(_)
                    | ObjectRef::Instance(_)
                    | ObjectRef::Function(_)
                    | ObjectRef::Closure(_)
            )
        {
            return form::held_literal(self.ctx, &mut self.uninterned, word);
        }
        self.datum(word)
    }

    /// Hand over the uninterned symbols the expanded forms name, with their
    /// identities.
    pub fn take_uninterned_symbols(
        &mut self,
    ) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.uninterned.take_symbols()
    }

    /// Convert a form into a [`Literal`] datum.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the object is not representable.
    pub fn datum(&mut self, word: Word) -> Result<Literal, FrontError> {
        form::literal(self.ctx, self.runtime, &mut self.uninterned, word)
    }

    /// Hand over the objects the expanded forms refer to by
    /// [`Literal::Object`], with their identities.
    pub fn take_objects(&mut self) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.uninterned.take_objects()
    }
}
