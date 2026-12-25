use ncl_clos::is_class_metaobject;
use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectRef, Runtime, ThreadContext, Word, make_cons,
};

use crate::declaration::{Declaration, is_standard_declaration, parse_declare_form};
use crate::error::FrontError;
use crate::form::classify_form;
use crate::literal::Literal;

use super::FormExpander;

impl FormExpander<'_> {
    /// Parse a `(declare ...)` form after expanding runtime-known type names.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the form is not a well-formed declaration
    /// or a runtime type expander fails.
    pub fn declarations(&mut self, form: Word) -> Result<Vec<Declaration>, FrontError> {
        let elements = self.elements(form)?;
        let Some((operator, specifiers)) = elements.split_first() else {
            return parse_declare_form(&Literal::Nil);
        };
        let operator = self.datum(operator.get())?;
        let mut declarations =
            parse_declare_form(&Literal::Cons(Box::new(operator), Box::new(Literal::Nil)))?;
        for specifier in specifiers {
            declarations.push(self.declaration(specifier)?);
        }
        Ok(declarations)
    }

    /// Parse one declaration specifier after expanding its type.
    fn declaration(&mut self, specifier: &HeapRootedWord) -> Result<Declaration, FrontError> {
        let elements = match self.elements(specifier.get()) {
            Ok(elements) => elements,
            Err(FrontError::ImproperList) => HeapRootedWords::default(),
            Err(error) => return Err(error),
        };
        let type_index = elements
            .first()
            .map(|head| self.declared_type_index(head))
            .transpose()?
            .flatten();
        let Some((type_index, declared)) = type_index.and_then(|index| {
            let declared = elements.get(index)?;
            Some((index, declared))
        }) else {
            let datum = self.datum(specifier.get())?;
            return Declaration::parse(&datum);
        };
        let expanded = if is_class_metaobject(self.ctx, self.runtime, declared.get())? {
            Word::TRUE
        } else {
            self.expand_declared_type(declared.get())?
        };
        let expanded = HeapRootedWord::new(self.ctx, expanded)?;
        if expanded.get() == declared.get() {
            let datum = self.datum(specifier.get())?;
            return Declaration::parse(&datum);
        }
        let mut data = Vec::with_capacity(elements.len());
        for (index, element) in elements.iter().enumerate() {
            let element = if index == type_index {
                &expanded
            } else {
                element
            };
            data.push(self.datum(element.get())?);
        }
        let data = data.iter().collect::<Vec<_>>();
        if type_index == 0 {
            Declaration::parse_abbreviated_type(&data)
        } else {
            Declaration::parse_elements(&data)
        }
    }

    /// The position of the type in a declaration that starts with `head`, or
    /// `None` when no type in it needs an expansion.
    ///
    /// `(type name*)` abbreviates `(type type name*)`, and every type but a
    /// plain symbol is expanded there too. `(values type*)`, a common extension
    /// that declares the values of a function, is recognized and has no effect.
    fn declared_type_index(&mut self, head: &HeapRootedWord) -> Result<Option<usize>, FrontError> {
        let word = head.get();
        if word.is_cons() || is_class_metaobject(self.ctx, self.runtime, word)? {
            return Ok(Some(0));
        }
        if word == Word::NIL
            || word == Word::TRUE
            || !matches!(classify_form(self.ctx, word), ObjectRef::Symbol(_))
        {
            return Ok(None);
        }
        let symbol = self.symbol(word)?;
        if !is_standard_declaration(&symbol.name)
            && !symbol.is_common_lisp("VALUES")
            && let Some(caller) = self.caller.as_deref_mut()
        {
            caller.check_declaration_name(self.ctx, self.runtime, head.get())?;
        }
        Ok(matches!(symbol.name.as_str(), "TYPE" | "FTYPE").then_some(1))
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
