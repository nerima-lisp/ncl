use super::*;
use crate::form::{elements, list};

/// The body form just before the expander's block, and the block itself.
fn block_in(
    ctx: &mut ThreadContext,
    form: Word,
    block: Word,
) -> Result<Option<(Word, Vec<Word>)>, ObjectError> {
    let mut previous = Word::NIL;
    let mut tail = form;
    while tail.is_cons() {
        let item = ncl_object::car(ctx, tail)?;
        if item.is_cons() {
            if ncl_object::car(ctx, item)? == block {
                return Ok(Some((previous, elements(ctx, item)?)));
            }
            if let Some(found) = block_in(ctx, item, block)? {
                return Ok(Some(found));
            }
        }
        previous = item;
        tail = ncl_object::cdr(ctx, tail)?;
    }
    Ok(None)
}

struct Fixture {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Fixture {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        Ok(Self { runtime, ctx })
    }

    fn symbol(&mut self, name: &str) -> Result<Word, ObjectError> {
        symbol(&mut self.ctx, &self.runtime, name)
    }

    fn list(&mut self, words: &[Word]) -> Result<Word, ObjectError> {
        list(&mut self.ctx, &self.runtime, words)
    }

    fn string(&mut self, text: &str) -> Result<Word, ObjectError> {
        let characters = text.chars().collect::<Vec<_>>();
        ncl_object::make_string(&mut self.ctx, &self.runtime, &characters)
    }

    /// `(declare (ignore variable))`.
    fn ignore(&mut self, variable: Word) -> Result<Word, ObjectError> {
        let ignore = self.symbol("IGNORE")?;
        let specifier = self.list(&[ignore, variable])?;
        let declare = self.symbol("DECLARE")?;
        self.list(&[declare, specifier])
    }

    /// The form before the block, and the block, in the expansion of
    /// `(operator name () body...)`.
    fn expand(
        &mut self,
        operator: &str,
        name: Word,
        body: &[Word],
    ) -> Result<(Word, Vec<Word>), ObjectError> {
        let head = self.symbol(operator)?;
        let mut parts = vec![head, name, Word::NIL];
        parts.extend_from_slice(body);
        let form = self.list(&parts)?;
        let callback = crate::callback_for(operator).ok_or(ObjectError::UndefinedFunction)?;
        let expansion = callback(
            &mut self.ctx,
            &self.runtime,
            &ncl_object::BuiltinArgs::new(&[form]),
            &mut ncl_object::MultipleValues::new(),
        )?;
        let block = self.symbol("BLOCK")?;
        block_in(&mut self.ctx, expansion, block)?.ok_or(ObjectError::TypeError)
    }
}

#[test]
fn a_declaration_after_a_docstring_stays_a_declaration() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.symbol("M")?;
    let variable = fixture.symbol("Y")?;
    let docstring = fixture.string("doc")?;
    let declaration = fixture.ignore(variable)?;
    let (previous, block) =
        fixture.expand("DEFMACRO", name, &[docstring, declaration, variable])?;
    assert_eq!(previous, declaration);
    assert_eq!(block[1..], [name, variable]);
    Ok(())
}

#[test]
fn a_lone_string_body_is_the_value_of_the_block() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.symbol("M")?;
    let value = fixture.string("value")?;
    let (_, block) = fixture.expand("DEFMACRO", name, &[value])?;
    assert_eq!(block[1..], [name, value]);
    Ok(())
}

#[test]
fn a_docstring_after_a_declaration_is_dropped() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.symbol("M")?;
    let variable = fixture.symbol("Y")?;
    let declaration = fixture.ignore(variable)?;
    let docstring = fixture.string("doc")?;
    let (previous, block) =
        fixture.expand("DEFMACRO", name, &[declaration, docstring, variable])?;
    assert_eq!(previous, declaration);
    assert_eq!(block[1..], [name, variable]);
    Ok(())
}

#[test]
fn the_body_runs_in_a_block_named_after_the_macro() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.symbol("M")?;
    let first = fixture.symbol("FIRST")?;
    let second = fixture.symbol("SECOND")?;
    let (_, block) = fixture.expand("DEFMACRO", name, &[first, second])?;
    assert_eq!(block[1..], [name, first, second]);
    Ok(())
}

#[test]
fn a_setf_compiler_macro_names_its_block_after_the_accessor() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let setf = fixture.symbol("SETF")?;
    let accessor = fixture.symbol("ACCESSOR")?;
    let name = fixture.list(&[setf, accessor])?;
    let body = fixture.symbol("BODY")?;
    let (_, block) = fixture.expand("DEFINE-COMPILER-MACRO", name, &[body])?;
    assert_eq!(block[1..], [accessor, body]);
    Ok(())
}

#[test]
fn a_compiler_macro_treats_its_docstring_and_declaration_alike() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let name = fixture.symbol("F")?;
    let variable = fixture.symbol("Y")?;
    let docstring = fixture.string("doc")?;
    let declaration = fixture.ignore(variable)?;
    let (previous, block) = fixture.expand(
        "DEFINE-COMPILER-MACRO",
        name,
        &[docstring, declaration, variable],
    )?;
    assert_eq!(previous, declaration);
    assert_eq!(block[1..], [name, variable]);
    Ok(())
}

#[test]
fn a_dotted_definition_or_setf_name_is_refused() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let head = fixture.symbol("DEFINE-COMPILER-MACRO")?;
    let setf = fixture.symbol("SETF")?;
    let one = Word::fixnum(1);
    let dotted_name = ncl_object::make_cons(&mut fixture.ctx, &fixture.runtime, setf, one)?;
    let named = fixture.list(&[head, dotted_name, Word::NIL])?;
    let dotted_form = ncl_object::make_cons(&mut fixture.ctx, &fixture.runtime, head, one)?;
    let callback =
        crate::callback_for("DEFINE-COMPILER-MACRO").ok_or(ObjectError::UndefinedFunction)?;
    for form in [named, dotted_form] {
        let result = callback(
            &mut fixture.ctx,
            &fixture.runtime,
            &ncl_object::BuiltinArgs::new(&[form]),
            &mut ncl_object::MultipleValues::new(),
        );
        assert!(result.is_err(), "{form:?}: {result:?}");
        let _ = fixture.ctx.take_pending_lisp_error();
    }
    Ok(())
}
