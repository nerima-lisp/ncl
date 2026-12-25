//! Tests for comparing two real numbers by exact value.

use ncl_lib_numbers::real_words_equal;
use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_complex, make_double,
};

#[test]
fn real_numbers_are_compared_without_rounding() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let two_to_the_53 = 1_i64 << 53;
    let float = make_double(&mut ctx, &runtime, 9_007_199_254_740_992.0)?;
    let float = HeapRootedWord::new(&ctx, float.into())?;
    let nan = make_double(&mut ctx, &runtime, f64::NAN)?;
    let nan = HeapRootedWord::new(&ctx, nan.into())?;
    let complex = make_complex(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(0))?;
    let complex = HeapRootedWord::new(&ctx, complex.into())?;
    for (left, right, expected) in [
        (float.get(), Word::fixnum(two_to_the_53), true),
        (float.get(), Word::fixnum(two_to_the_53 + 1), false),
        (nan.get(), nan.get(), false),
        (complex.get(), Word::fixnum(1), false),
    ] {
        assert_eq!(real_words_equal(&ctx, left, right), Ok(expected));
        assert_eq!(real_words_equal(&ctx, right, left), Ok(expected));
    }
    Ok(())
}

#[test]
fn an_argument_that_is_not_a_number_is_an_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let one = Word::fixnum(1);
    for (left, right) in [(Word::NIL, one), (one, Word::NIL)] {
        assert_eq!(
            real_words_equal(&ctx, left, right),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}
