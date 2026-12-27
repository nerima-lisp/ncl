//! `COERCE` to compound vector types and to types that name no vector.

use ncl_arrays::{ArrayElementType, ArrayOptions, make_array};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word,
    array_offset, make_cons, put, simple_vector_ref,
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
        ncl_arrays::register_layouts(&runtime)?;
        ncl_types::register(&runtime, &mut ctx)?;
        ncl_types::builtins::register(&runtime, &mut ctx)?;
        Ok(Self { runtime, ctx })
    }

    fn symbol(&mut self, name: &str) -> Result<Word, ObjectError> {
        let package = self
            .runtime
            .find_package(&self.ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        let interned = Package::from_word(package).intern(&mut self.ctx, &self.runtime, name)?;
        Ok(interned.0)
    }

    fn list(&mut self, items: &[Word]) -> Result<Word, ObjectError> {
        let runtime = &self.runtime;
        ncl_object::with_rooted_slice(&mut self.ctx, items, |ctx, items| {
            let mut list = Word::NIL;
            for item in items.iter().rev() {
                list = make_cons(ctx, runtime, *item, list)?;
            }
            Ok(list)
        })
    }

    /// The type specifier `(operator argument...)`.
    fn compound(&mut self, operator: &str, arguments: &[&str]) -> Result<Word, ObjectError> {
        let mut items = vec![self.symbol(operator)?];
        for name in arguments {
            items.push(self.symbol(name)?);
        }
        self.list(&items)
    }

    fn coerce(&mut self, object: Word, specifier: Word) -> Result<Word, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", "COERCE")
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)?;
        self.runtime
            .call_builtin(&mut self.ctx, function, &[object, specifier])
    }
}

#[test]
fn a_vector_type_checks_each_element() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let numbers = lisp.list(&[Word::fixnum(4), Word::fixnum(5)])?;
    let numbers = HeapRootedWord::new(&lisp.ctx, numbers)?;
    let names = lisp.list(&[Word::TRUE])?;
    let names = HeapRootedWord::new(&lisp.ctx, names)?;
    for element_type in ["FIXNUM", "INTEGER"] {
        let specifier = lisp.compound("VECTOR", &[element_type])?;
        let specifier = HeapRootedWord::new(&lisp.ctx, specifier)?;
        let vector = lisp.coerce(numbers.get(), specifier.get())?;
        for (index, expected) in [4, 5].into_iter().enumerate() {
            assert_eq!(
                simple_vector_ref(&lisp.ctx, vector, index),
                Ok(Word::fixnum(expected)),
                "{element_type}"
            );
        }
        assert_eq!(
            lisp.coerce(names.get(), specifier.get()),
            Err(ObjectError::TypeError),
            "{element_type}"
        );
    }
    let specifier = lisp.compound("VECTOR", &["FLOAT"])?;
    assert_eq!(
        lisp.coerce(numbers.get(), specifier),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn a_union_of_types_is_no_vector_type() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let characters = lisp.list(&[Word::character(97)])?;
    let characters = HeapRootedWord::new(&lisp.ctx, characters)?;
    let unions: [&[&str]; 5] = [
        &["STRING", "SYMBOL", "INTEGER"],
        &["SYMBOL", "STRING"],
        &["STRING", "INTEGER"],
        &["BIT-VECTOR", "STRING"],
        &["STRING", "BIT-VECTOR"],
    ];
    for members in unions {
        let specifier = lisp.compound("OR", members)?;
        assert_eq!(
            lisp.coerce(characters.get(), specifier),
            Err(ObjectError::TypeError),
            "{members:?}"
        );
    }
    Ok(())
}

#[test]
fn a_list_becomes_no_matrix_and_no_vector_of_another_length() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let array = lisp.symbol("ARRAY")?;
    let ranks = lisp.list(&[Word::fixnum(1), Word::fixnum(1)])?;
    let length = lisp.list(&[Word::fixnum(2)])?;
    let object = lisp.list(&[Word::fixnum(1)])?;
    for dimensions in [ranks, length, Word::fixnum(2)] {
        let specifier = lisp.list(&[array, Word::TRUE, dimensions])?;
        assert_eq!(lisp.coerce(object, specifier), Err(ObjectError::TypeError));
    }
    Ok(())
}

#[test]
fn an_object_without_elements_becomes_no_vector() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let vector = lisp.symbol("VECTOR")?;
    let dotted = make_cons(
        &mut lisp.ctx,
        &lisp.runtime,
        Word::fixnum(1),
        Word::fixnum(2),
    )?;
    for object in [Word::fixnum(3), dotted] {
        assert_eq!(lisp.coerce(object, vector), Err(ObjectError::TypeError));
    }
    let function = lisp.symbol("FUNCTION")?;
    for object in [Word::fixnum(3), dotted] {
        assert_eq!(lisp.coerce(object, function), Err(ObjectError::TypeError));
    }
    Ok(())
}

#[test]
fn a_damaged_array_is_reported_and_not_converted() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::NIL,
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let list = lisp.symbol("LIST")?;
    let array = lisp.symbol("ARRAY")?;
    let length = lisp.list(&[Word::fixnum(1)])?;
    let sized = lisp.list(&[array, Word::TRUE, length])?;
    let damaged = make_array(&mut lisp.ctx, &lisp.runtime, &[1], options)?;
    let dimension = array_offset::DYNAMIC_BASE;
    put(&mut lisp.ctx, damaged, dimension, Word::NIL)?;
    for specifier in [list, sized] {
        assert_eq!(lisp.coerce(damaged, specifier), Err(ObjectError::Layout));
    }
    // The dimension now claims elements that the storage does not have.
    put(&mut lisp.ctx, damaged, dimension, Word::fixnum(9))?;
    for specifier in [list, sized] {
        assert!(lisp.coerce(damaged, specifier).is_err());
    }
    Ok(())
}
