//! `TYPE-OF` on instances of every kind of class descriptor.

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_instance,
    make_simple_vector, make_string,
};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Lisp {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_types::register(&runtime, &mut ctx)?;
        ncl_types::builtins::register(&runtime, &mut ctx)?;
        Ok(Self { runtime, ctx })
    }

    fn symbol(&mut self, name: &str) -> Result<Word, ObjectError> {
        let package = self
            .runtime
            .find_package(&self.ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        Ok(Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)?
            .0)
    }

    fn string(&mut self, text: &str) -> Result<Word, ObjectError> {
        make_string(
            &mut self.ctx,
            &self.runtime,
            &text.chars().collect::<Vec<_>>(),
        )
    }

    fn class(&mut self, fields: &[Word]) -> Result<Word, ObjectError> {
        make_simple_vector(&mut self.ctx, &self.runtime, fields)
    }

    fn type_of_instance(&mut self, class: Word) -> Result<Word, ObjectError> {
        let instance = make_instance(&mut self.ctx, &self.runtime, class, &[])?.into();
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", "TYPE-OF")
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)?;
        self.runtime
            .call_builtin(&mut self.ctx, function, &[instance])
    }
}

/// A descriptor as long as those of ncl-clos, with CLASS-NAME in field 5.
const fn clos_fields(defining: Word, proper: Word) -> [Word; 7] {
    [
        defining,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        proper,
        Word::NIL,
    ]
}

#[test]
fn a_registered_class_with_a_string_name_gives_the_standard_symbol() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let pathname = lisp.symbol("PATHNAME")?;
    let name = lisp.string("PATHNAME")?;
    let class = lisp.class(&clos_fields(name, name))?;
    lisp.runtime
        .define_class(&mut lisp.ctx, "PATHNAME", class)?;
    assert_eq!(lisp.type_of_instance(class)?, pathname);

    let error = lisp.symbol("SIMPLE-ERROR")?;
    let name = lisp.string("SIMPLE-ERROR")?;
    let condition = lisp.class(&[name, Word::NIL, Word::NIL])?;
    lisp.runtime
        .define_class(&mut lisp.ctx, "SIMPLE-ERROR", condition)?;
    assert_eq!(lisp.type_of_instance(condition)?, error);
    Ok(())
}

#[test]
fn a_registered_class_with_a_symbol_name_gives_that_symbol() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let name = lisp.symbol("NCL-NAMED-CLASS")?;
    let class = lisp.class(&clos_fields(name, name))?;
    assert_eq!(lisp.type_of_instance(class)?, class);
    lisp.runtime
        .define_class(&mut lisp.ctx, "NCL-NAMED-CLASS", class)?;
    assert_eq!(lisp.type_of_instance(class)?, name);
    Ok(())
}

#[test]
fn a_class_no_symbol_leads_to_stands_for_itself() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let name = lisp.string("NCL-NAME-OUTSIDE-COMMON-LISP")?;
    let foreign = lisp.class(&[name, Word::NIL, Word::NIL])?;
    lisp.runtime
        .define_class(&mut lisp.ctx, "NCL-NAME-OUTSIDE-COMMON-LISP", foreign)?;
    let unregistered_name = lisp.string("NCL-UNREGISTERED")?;
    let unregistered = lisp.class(&[unregistered_name, Word::NIL, Word::NIL])?;
    let anonymous = lisp.class(&clos_fields(name, Word::NIL))?;
    let numbered = lisp.class(&clos_fields(name, Word::fixnum(5)))?;
    for class in [foreign, unregistered, anonymous, numbered] {
        assert_eq!(lisp.type_of_instance(class)?, class);
    }
    Ok(())
}
