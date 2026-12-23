//! Symbol macros used as places (CLHS 5.1.2.8).
//!
//! A symbol macro in a place position stands for its source form, so the form
//! is substituted before the macro that stores into the place is expanded.
//! That macro then evaluates each subform of the place once, in order.

use ncl_object::{HeapRootedWord, Package, Word};

use super::declared_types::list_from_words;
use super::{FormExpander, SYMBOL_MACRO_LIMIT};
use crate::ast::Expr;
use crate::error::FrontError;
use crate::symbols::SymbolRef;

/// Whether element `index` of a `length` element `operator` form is a place.
fn is_place(operator: &str, index: usize, length: usize) -> bool {
    if matches!(operator, "SETF" | "PSETF") {
        index % 2 == 1
    } else if matches!(operator, "INCF" | "DECF" | "POP" | "REMF") {
        index == 1
    } else if matches!(operator, "PUSH" | "PUSHNEW") {
        index == 2
    } else if operator == "ROTATEF" {
        index > 0
    } else {
        operator == "SHIFTF" && index > 0 && index + 1 < length
    }
}

impl FormExpander<'_> {
    /// Follow `form` through symbol macros to the place it stands for.
    ///
    /// The result is `form` itself unless it names a symbol macro. A symbol
    /// macro that expands to a constant is not followed.
    pub(crate) fn symbol_macro_place(
        &mut self,
        form: &HeapRootedWord,
    ) -> Result<HeapRootedWord, FrontError> {
        let mut place = form.get();
        for _ in 0..SYMBOL_MACRO_LIMIT {
            if place.is_cons() {
                break;
            }
            let Ok(name) = self.symbol(place) else {
                break;
            };
            let Some(definition) = self.env.lookup_symbol_macro(&name) else {
                break;
            };
            if matches!(definition.expansion, Expr::Constant(_)) {
                break;
            }
            let Some((_, source)) = self
                .symbol_macro_places
                .iter()
                .rev()
                .find(|(bound, _)| *bound == name)
            else {
                break;
            };
            place = source.get();
        }
        Ok(HeapRootedWord::new(self.ctx, place)?)
    }

    /// Expand `(setf place value)` for the source form of a symbol macro.
    pub(crate) fn expand_place_assignment(
        &mut self,
        place: &HeapRootedWord,
        value: &HeapRootedWord,
    ) -> Result<Expr, FrontError> {
        let setf_symbol = self
            .runtime
            .find_package(self.ctx, "COMMON-LISP")
            .and_then(|package| {
                Package::from_word(package)
                    .find_symbol_by_name(self.ctx, "SETF")
                    .ok()
                    .flatten()
            });
        let Some((operator, _)) =
            setf_symbol.filter(|_| self.assignment_depth < SYMBOL_MACRO_LIMIT)
        else {
            return Err(FrontError::MalformedForm {
                operator: SymbolRef::interned("COMMON-LISP", "SETQ"),
                detail: "a symbol macro expansion cannot be assigned".to_owned(),
            });
        };
        self.assignment_depth += 1;
        let expanded = list_from_words(
            self.ctx,
            self.runtime,
            &[operator, place.get(), value.get()],
        )
        .and_then(|form| self.expand(form));
        self.assignment_depth -= 1;
        expanded
    }

    /// Replace the symbol macros in the place positions of a `SETF` family
    /// form, or return `None` when there is nothing to replace.
    pub(super) fn substitute_places(
        &mut self,
        operator: &SymbolRef,
        elements: &[HeapRootedWord],
    ) -> Result<Option<Word>, FrontError> {
        if operator.package_name() != Some("COMMON-LISP") {
            return Ok(None);
        }
        let mut places = Vec::with_capacity(elements.len());
        let mut replaced = false;
        for (index, element) in elements.iter().enumerate() {
            let place = if is_place(&operator.name, index, elements.len()) {
                let place = self.symbol_macro_place(element)?;
                replaced |= place.get() != element.get();
                place
            } else {
                HeapRootedWord::new(self.ctx, element.get())?
            };
            places.push(place);
        }
        if !replaced {
            return Ok(None);
        }
        let words = places.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
        list_from_words(self.ctx, self.runtime, &words).map(Some)
    }
}
