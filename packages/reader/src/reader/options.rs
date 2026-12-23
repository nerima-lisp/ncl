use std::rc::Rc;

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, symbol_value};

use crate::error::ReadError;
use crate::readtable::Readtable;
use crate::token::intern_common_lisp;

use super::{ReadOptions, ReadSuppression};

impl ReadOptions {
    /// Set the active readtable.
    ///
    /// # Errors
    /// Returns an object-layer failure when the readtable cannot be rooted.
    pub fn set_readtable(
        &mut self,
        ctx: &ThreadContext,
        readtable: Readtable,
    ) -> Result<(), ObjectError> {
        self.readtable = root_readtable(ctx, readtable)?;
        Ok(())
    }

    /// Set the active readtable to one the caller has already rooted.
    pub(crate) fn share_readtable(&mut self, readtable: Rc<HeapRootedWord>) {
        self.readtable = readtable;
    }

    /// Return the active readtable.
    #[must_use]
    pub fn readtable(&self) -> Readtable {
        Readtable::from_object(ncl_readtables::Readtable::from_word(self.readtable.get()))
    }
}

pub(super) fn root_readtable(
    ctx: &ThreadContext,
    readtable: Readtable,
) -> Result<Rc<HeapRootedWord>, ObjectError> {
    HeapRootedWord::new(ctx, readtable.object().as_word()).map(Rc::new)
}

pub fn is_read_suppressed(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    opts: &ReadOptions,
) -> Result<bool, ReadError> {
    match opts.read_suppression() {
        ReadSuppression::Keep => Ok(false),
        ReadSuppression::Discard => Ok(true),
        ReadSuppression::Dynamic => {
            if let Some(suppressed) = opts.cached_read_suppression() {
                Ok(suppressed)
            } else {
                let suppressed = current_read_suppression(ctx, runtime)?;
                opts.cache_read_suppression(suppressed);
                Ok(suppressed)
            }
        }
    }
}

pub fn current_read_suppression(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<bool, ReadError> {
    let symbol = intern_common_lisp(ctx, runtime, "*READ-SUPPRESS*")?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    Ok(symbol_value(ctx, symbol.get())? != Word::NIL)
}
