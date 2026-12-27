use super::{DynamicFrame, HeapRootedWord, ObjectError, ProgvBinding, ThreadContext, Word};
use super::{restore_progv_bindings, set_symbol_value, symbol_value};

impl ThreadContext {
    /// Establish one dynamic binding using the same frame as `progv`.
    ///
    /// # Errors
    /// Returns an object error if the symbol or its value cell is invalid.
    pub fn enter_single_binding(&mut self, symbol: Word, value: Word) -> Result<(), ObjectError> {
        let previous = symbol_value(self, symbol)?;
        let bindings = vec![ProgvBinding {
            symbol: HeapRootedWord::new(self, symbol)?,
            previous: HeapRootedWord::new(self, previous)?,
        }];
        if let Err(error) = set_symbol_value(self, symbol, value) {
            return match restore_progv_bindings(self, bindings) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(rollback_error),
            };
        }
        self.push_frame(DynamicFrame::Progv { bindings });
        Ok(())
    }
}
