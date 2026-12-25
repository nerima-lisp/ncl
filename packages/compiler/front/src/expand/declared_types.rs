use ncl_clos::is_class_metaobject;
use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word,
    car, make_cons,
};

use crate::declaration::{Declaration, is_standard_declaration, parse_declare_form};
use crate::error::FrontError;
use crate::form::classify_form;

use super::FormExpander;

impl FormExpander<'_> {
    /// Parse a `(declare ...)` form after expanding runtime-known type names.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the form is not a well-formed declaration
    /// or a runtime type expander fails.
    pub fn declarations(&mut self, form: Word) -> Result<Vec<Declaration>, FrontError> {
        let form = HeapRootedWord::new(self.ctx, form)?;
        let elements = self.elements(form.get())?;
        let Some(operator) = elements.first() else {
            let datum = self.datum(form.get())?;
            return parse_declare_form(&datum);
        };

        let mut rewritten = Vec::with_capacity(elements.len().saturating_sub(1));
        let mut changed = false;
        for declaration in elements.iter().skip(1) {
            let declaration = HeapRootedWord::new(self.ctx, declaration.get())?;
            let mut declaration_elements = match self.elements(declaration.get()) {
                Ok(elements) => elements,
                Err(FrontError::ImproperList) => {
                    rewritten.push(declaration);
                    continue;
                }
                Err(error) => return Err(error),
            };
            if self.starts_with_type(&declaration_elements)? {
                let package = self.runtime.find_package(self.ctx, "COMMON-LISP");
                let (operator, _) = Package::from_word(package.ok_or(ObjectError::Layout)?)
                    .find_symbol_by_name(self.ctx, "TYPE")?
                    .ok_or(ObjectError::Layout)?;
                let full = make_cons(self.ctx, self.runtime, operator, declaration.get())?;
                declaration.set(full);
                declaration_elements = self.elements(full)?;
                changed = true;
            }
            let Some(specifier) = declaration_elements.first() else {
                rewritten.push(declaration);
                continue;
            };
            if !matches!(
                classify_form(self.ctx, specifier.get()),
                ObjectRef::Symbol(_)
            ) {
                rewritten.push(declaration);
                continue;
            }
            let specifier_name = self.symbol(specifier.get())?.name;
            if !is_standard_declaration(&specifier_name)
                && let Some(caller) = self.caller.as_deref_mut()
            {
                caller.check_declaration_name(self.ctx, self.runtime, specifier.get())?;
            }
            if !matches!(specifier_name.as_str(), "TYPE" | "FTYPE")
                || declaration_elements.len() < 2
            {
                rewritten.push(declaration);
                continue;
            }

            let type_specifier = HeapRootedWord::new(
                self.ctx,
                declaration_elements
                    .get(1)
                    .ok_or(FrontError::ImproperList)?
                    .get(),
            )?;
            let expanded = if is_class_metaobject(self.ctx, self.runtime, type_specifier.get())? {
                Word::TRUE
            } else {
                self.expand_declared_type(type_specifier.get())?
            };
            let expanded = HeapRootedWord::new(self.ctx, expanded)?;
            if expanded.get() == type_specifier.get() {
                rewritten.push(declaration);
                continue;
            }

            let mut parts = declaration_elements
                .iter()
                .map(HeapRootedWord::get)
                .collect::<Vec<_>>();
            *parts.get_mut(1).ok_or(FrontError::ImproperList)? = expanded.get();
            let replacement = list_from_words(self.ctx, self.runtime, &parts)?;
            rewritten.push(HeapRootedWord::new(self.ctx, replacement)?);
            changed = true;
        }

        if !changed {
            let datum = self.datum(form.get())?;
            return parse_declare_form(&datum);
        }

        let mut words = Vec::with_capacity(rewritten.len() + 1);
        words.push(operator.get());
        words.extend(rewritten.iter().map(HeapRootedWord::get));
        let rewritten_form = list_from_words(self.ctx, self.runtime, &words)?;
        let rewritten_form = HeapRootedWord::new(self.ctx, rewritten_form)?;
        let datum = self.datum(rewritten_form.get())?;
        parse_declare_form(&datum)
    }

    /// Whether a declaration is the abbreviation `(type name*)` of
    /// `(type type name*)` with a type that is not a plain symbol.
    fn starts_with_type(&mut self, elements: &HeapRootedWords) -> Result<bool, FrontError> {
        let Some(head) = elements.first().map(HeapRootedWord::get) else {
            return Ok(false);
        };
        if head == Word::TRUE || head == Word::NIL {
            return Ok(true);
        }
        if head.is_cons() {
            let operator = car(self.ctx, head)?;
            return Ok(matches!(
                classify_form(self.ctx, operator),
                ObjectRef::Symbol(_)
            ));
        }
        if matches!(classify_form(self.ctx, head), ObjectRef::Symbol(_)) {
            return Ok(self.symbol(head)?.is_named("COMMON-LISP", "T"));
        }
        Ok(is_class_metaobject(self.ctx, self.runtime, head)?)
    }

    fn expand_declared_type(&mut self, specifier: Word) -> Result<Word, FrontError> {
        if let Some(caller) = self.caller.as_deref_mut() {
            caller.expand_type_specifier(self.ctx, self.runtime, specifier)
        } else {
            Ok(specifier)
        }
    }
}

pub(super) fn list_from_words(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    words: &[Word],
) -> Result<Word, FrontError> {
    ncl_object::with_roots(ctx, words, |ctx, words| {
        let mut result = Word::NIL;
        for word in words.iter().rev() {
            result = ncl_object::with_root(ctx, &mut result, |ctx, result| {
                make_cons(ctx, runtime, **word, *result)
            })?;
        }
        Ok(result)
    })
    .map_err(Into::into)
}
