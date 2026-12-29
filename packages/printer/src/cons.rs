//! List printing.

use ncl_object::{
    ObjectError, ObjectRef, Runtime, ThreadContext, Word, car, cdr, classify_object, symbol_name,
    symbol_package,
};

use crate::array::string_characters;
use crate::error::PrintError;
use crate::print::Printer;

impl Printer<'_> {
    /// Print a cons as a list, a dotted pair, or a quote abbreviation.
    ///
    /// An abbreviation has no place for the label of the tail. When
    /// `*print-length*` is zero, a list does not show the tail either.
    pub fn print_cons(&mut self, list: Word) -> Result<(), PrintError> {
        let tail = cdr(self.ctx, list)?;
        let shows_tail = self.options.length().is_none_or(|length| length.get() > 0);
        if !(shows_tail && self.tail_is_shared(tail))
            && let Some(abbreviation) = abbreviation(self.ctx, self.runtime, list)?
        {
            self.write_str(abbreviation)?;
            let quoted = car(self.ctx, tail)?;
            return self.print(quoted);
        }
        self.write_char('(')?;
        let indent = self.column;
        let mut cursor = list;
        let mut count = 0usize;
        let mut first = true;
        loop {
            if let Some(limit) = self.options.length().map(crate::options::NonNegative::get)
                && count == limit
            {
                if count > 0 {
                    self.write_char(' ')?;
                }
                self.write_str("...")?;
                break;
            }
            if !first {
                self.separator(indent)?;
            }
            first = false;
            let head = car(self.ctx, cursor)?;
            self.print(head)?;
            count += 1;
            let tail = cdr(self.ctx, cursor)?;
            if tail == Word::NIL {
                break;
            }
            if tail.is_cons() && !self.tail_is_shared(tail) {
                cursor = tail;
            } else {
                self.write_str(" . ")?;
                self.print(tail)?;
                break;
            }
        }
        self.write_char(')')
    }
}

/// Detect the `'` and `#'` reader abbreviations.
pub fn abbreviation(
    ctx: &ThreadContext,
    runtime: &Runtime,
    list: Word,
) -> Result<Option<&'static str>, ObjectError> {
    let head = car(ctx, list)?;
    if head == Word::NIL || !matches!(classify_object(ctx, head), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    if runtime.find_package(ctx, "COMMON-LISP") != Some(symbol_package(ctx, head)?) {
        return Ok(None);
    }
    let tail = cdr(ctx, list)?;
    if tail == Word::NIL || !tail.is_cons() || cdr(ctx, tail)? != Word::NIL {
        return Ok(None);
    }
    let name: String = string_characters(ctx, symbol_name(ctx, head)?)?
        .into_iter()
        .collect();
    Ok([("QUOTE", "'"), ("FUNCTION", "#'")]
        .into_iter()
        .find_map(|(operator, prefix)| (operator == name).then_some(prefix)))
}
