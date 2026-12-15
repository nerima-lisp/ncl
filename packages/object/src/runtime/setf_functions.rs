//! Global SETF function bindings.
use super::{HashTable, ObjectError, Runtime, ThreadContext, Word};

impl Runtime {
    /// Look up a global SETF function by its base symbol.
    ///
    /// # Errors
    /// Returns an object error if the table or symbol is invalid.
    pub fn setf_function(
        &self,
        ctx: &mut ThreadContext,
        symbol: Word,
    ) -> Result<Option<Word>, ObjectError> {
        crate::symbol_name(ctx, symbol)?;
        HashTable::from_word(Self::table(&self.setf_functions)?).get(ctx, symbol)
    }

    /// Install a global SETF function under its base symbol.
    ///
    /// # Errors
    /// Returns an object error if the table or symbol is invalid.
    pub fn set_setf_function(
        &self,
        ctx: &mut ThreadContext,
        symbol: Word,
        function: Word,
    ) -> Result<(), ObjectError> {
        crate::symbol_name(ctx, symbol)?;
        HashTable::from_word(Self::table(&self.setf_functions)?).insert(ctx, self, symbol, function)
    }

    /// Remove a global SETF function under its base symbol.
    ///
    /// # Errors
    /// Returns an object error if the table or symbol is invalid.
    pub fn remove_setf_function(
        &self,
        ctx: &mut ThreadContext,
        symbol: Word,
    ) -> Result<(), ObjectError> {
        crate::symbol_name(ctx, symbol)?;
        HashTable::from_word(Self::table(&self.setf_functions)?)
            .remove(ctx, self, symbol)
            .map(|_| ())
    }
}
