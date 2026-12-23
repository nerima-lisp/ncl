//! Error branches of the MAKE-ARRAY option and `:element-type` parsing.

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word,
    make_bignum_from_i128, make_cons, make_string,
};

struct Fixture {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Fixture {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_lib_arrays::register(&runtime)?;
        Ok(Self { runtime, ctx })
    }

    fn symbol(&mut self, package: &str, name: &str) -> Result<HeapRootedWord, ObjectError> {
        let package = self.runtime.ensure_package(&mut self.ctx, package)?;
        let (symbol, _) = Package::from_word(package).intern(&mut self.ctx, &self.runtime, name)?;
        HeapRootedWord::new(&self.ctx, symbol)
    }

    fn list(&mut self, items: &[&HeapRootedWord]) -> Result<HeapRootedWord, ObjectError> {
        let result = HeapRootedWord::new(&self.ctx, Word::NIL)?;
        for item in items.iter().rev() {
            let cons = make_cons(&mut self.ctx, &self.runtime, item.get(), result.get())?;
            result.set(cons);
        }
        Ok(result)
    }

    fn bignum(&mut self, value: i128) -> Result<HeapRootedWord, ObjectError> {
        let value: Word = make_bignum_from_i128(&mut self.ctx, &self.runtime, value)?.into();
        HeapRootedWord::new(&self.ctx, value)
    }

    fn make_array(&mut self, args: &[Word]) -> Result<Word, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", "MAKE-ARRAY")
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function).map_err(|_| ObjectError::TypeError)?;
        self.runtime.call_builtin(&mut self.ctx, function, args)
    }
}

#[test]
fn keyword_without_a_value_is_rejected() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let key = fixture.symbol("KEYWORD", "ADJUSTABLE")?;

    let result = fixture.make_array(&[Word::fixnum(1), key.get()]);

    assert_eq!(result, Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn malformed_element_type_bounds_are_rejected() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let key = fixture.symbol("KEYWORD", "ELEMENT-TYPE")?;

    let integer = fixture.symbol("COMMON-LISP", "INTEGER")?;
    let text = make_string(&mut fixture.ctx, &fixture.runtime, &['a'])?;
    let text = HeapRootedWord::new(&fixture.ctx, text)?;
    let bound = fixture.list(&[&text])?;
    let non_integer_bound = fixture.list(&[&integer, &bound])?;

    let unsigned_byte = fixture.symbol("COMMON-LISP", "UNSIGNED-BYTE")?;
    let negative = fixture.bignum(-(1_i128 << 70))?;
    let negative_size = fixture.list(&[&unsigned_byte, &negative])?;

    for element_type in [non_integer_bound, negative_size] {
        let result = fixture.make_array(&[Word::fixnum(1), key.get(), element_type.get()]);
        assert_eq!(result, Err(ObjectError::TypeError));
    }
    Ok(())
}

#[test]
fn mod_element_type_compares_fixnums_and_bignums() -> Result<(), ObjectError> {
    let mut fixture = Fixture::new()?;
    let element_type_key = fixture.symbol("KEYWORD", "ELEMENT-TYPE")?;
    let initial_element_key = fixture.symbol("KEYWORD", "INITIAL-ELEMENT")?;
    let modulo = fixture.symbol("COMMON-LISP", "MOD")?;
    let large = fixture.bignum(1_i128 << 70)?;
    let large_mod = fixture.list(&[&modulo, &large])?;
    let ten = HeapRootedWord::new(&fixture.ctx, Word::fixnum(10))?;
    let small_mod = fixture.list(&[&modulo, &ten])?;

    let accepted = fixture.make_array(&[
        Word::fixnum(1),
        element_type_key.get(),
        large_mod.get(),
        initial_element_key.get(),
        Word::fixnum(5),
    ]);
    assert!(accepted.is_ok(), "{accepted:?}");

    let rejected = fixture.make_array(&[
        Word::fixnum(1),
        element_type_key.get(),
        small_mod.get(),
        initial_element_key.get(),
        large.get(),
    ]);
    assert_eq!(rejected, Err(ObjectError::TypeError));
    Ok(())
}
