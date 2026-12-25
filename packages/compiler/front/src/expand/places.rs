//! Symbol macros used as places (CLHS 5.1.2.8).
//!
//! A symbol macro in a place position stands for its source form, so the form
//! is substituted before the macro that stores into the place is expanded.
//! That macro then evaluates each subform of the place once, in order.

use ncl_object::{HeapRootedWord, Package, Word, car, global_symbol_macro, symbol_is_constant};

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

fn unassignable() -> FrontError {
    FrontError::MalformedForm {
        operator: SymbolRef::interned("COMMON-LISP", "SETQ"),
        detail: "a symbol macro expansion cannot be assigned".to_owned(),
    }
}

impl FormExpander<'_> {
    /// Follow `form` through symbol macros to the place it stands for.
    ///
    /// The place inside a `(the type place)` form is followed too. The result
    /// is `form` itself unless a symbol macro was replaced. A symbol macro that
    /// expands to a constant is not followed.
    ///
    /// # Errors
    ///
    /// Returns [`FrontError::MalformedForm`] when more than
    /// `SYMBOL_MACRO_LIMIT` symbol macros follow one another.
    pub(crate) fn symbol_macro_place(
        &mut self,
        form: &HeapRootedWord,
    ) -> Result<HeapRootedWord, FrontError> {
        self.follow_place(form, SYMBOL_MACRO_LIMIT)
    }

    fn follow_place(
        &mut self,
        form: &HeapRootedWord,
        remaining: usize,
    ) -> Result<HeapRootedWord, FrontError> {
        if let Some((_, source)) = self.symbol_macro_source(form.get())? {
            let remaining = remaining.checked_sub(1).ok_or_else(unassignable)?;
            return self.follow_place(&source, remaining);
        }
        if self.is_the_form(form.get())? {
            let parts = self.elements(form.get())?;
            if let [the, type_specifier, inner] = parts.as_slice() {
                let place = self.follow_place(inner, remaining)?;
                if place.get() != inner.get() {
                    let words = [the.get(), type_specifier.get(), place.get()];
                    let wrapped = list_from_words(self.ctx, self.runtime, &words)?;
                    return Ok(HeapRootedWord::new(self.ctx, wrapped)?);
                }
            }
        }
        Ok(HeapRootedWord::new(self.ctx, form.get())?)
    }

    /// The name of the symbol macro `form` and the source form it expands to. A
    /// symbol macro that expands to a constant is left out.
    pub(super) fn symbol_macro_source(
        &mut self,
        form: Word,
    ) -> Result<Option<(SymbolRef, HeapRootedWord)>, FrontError> {
        let Ok(name) = self.symbol(form) else {
            return Ok(None);
        };
        let form = self.symbol_macro_form(&name, form)?.filter(|form| {
            form.is_cons() || symbol_is_constant(self.ctx, *form).is_ok_and(|constant| !constant)
        });
        let source = form.map(|form| HeapRootedWord::new(self.ctx, form));
        Ok(source.transpose()?.map(|source| (name, source)))
    }

    /// The form that a reference to `symbol`, whose name is `name`, stands for,
    /// or `None` when it is not a symbol macro.
    pub(super) fn symbol_macro_form(
        &mut self,
        name: &SymbolRef,
        symbol: Word,
    ) -> Result<Option<Word>, FrontError> {
        if self.env.lookup_symbol_macro(name).is_some() {
            let mut sources = self.symbol_macro_places.iter().rev();
            let source = sources.find(|(bound, _)| bound == name);
            return Ok(source.map(|(_, source)| source.get()));
        }
        if self.env.binds_variable(name) {
            return Ok(None);
        }
        Ok(global_symbol_macro(self.ctx, self.runtime, symbol)?)
    }

    /// Whether a reference to `symbol`, whose name is `name`, is a symbol macro.
    pub(crate) fn names_symbol_macro(
        &mut self,
        name: &SymbolRef,
        symbol: Word,
    ) -> Result<bool, FrontError> {
        Ok(self.symbol_macro_form(name, symbol)?.is_some())
    }

    fn is_the_form(&mut self, form: Word) -> Result<bool, FrontError> {
        if !form.is_cons() {
            return Ok(false);
        }
        let head = car(self.ctx, form)?;
        Ok(self
            .symbol(head)
            .is_ok_and(|name| name.is_common_lisp("THE")))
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
            return Err(unassignable());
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
