//! Range reads and writes of the payload of one object.

use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, car, make_cons, make_simple_vector, make_string,
    make_symbol, simple_vector_ref, with_rooted_slice,
};

const SYMBOL: u8 = ncl_object::layout::widetag::SYMBOL;
const VECTOR: u8 = ncl_object::layout::widetag::SIMPLE_VECTOR;
/// The payload slot of element 0; slot 0 holds the length.
const ELEMENTS: usize = 1;

fn registered(runtime: &Runtime) -> Result<ThreadContext, ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    Ok(ctx)
}

fn fixnums(values: std::ops::Range<i64>) -> Vec<Word> {
    values.map(Word::fixnum).collect()
}

#[test]
fn a_range_write_changes_only_its_slots() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = registered(&runtime)?;
    let vector = make_simple_vector(&mut ctx, &runtime, &fixnums(0..6))?;

    let moved = ctx.read_object_words(vector, VECTOR, ELEMENTS..ELEMENTS + 4)?;
    assert_eq!(moved, fixnums(0..4));
    ctx.write_object_words(vector, VECTOR, ELEMENTS + 1, moved.into_iter())?;
    ctx.write_object_words(
        vector,
        VECTOR,
        ELEMENTS + 5,
        std::iter::repeat_n(Word::TRUE, 1),
    )?;

    let expected = [0, 0, 1, 2, 3].map(Word::fixnum);
    for (index, value) in expected.into_iter().chain([Word::TRUE]).enumerate() {
        assert_eq!(simple_vector_ref(&ctx, vector, index), Ok(value));
    }
    assert_eq!(ctx.read_object_words(vector, VECTOR, 3..3), Ok(Vec::new()));
    Ok(())
}

#[test]
fn a_range_outside_the_object_or_of_another_type_is_refused() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = registered(&runtime)?;
    let name = make_string(&mut ctx, &runtime, &['S'])?;
    let symbol = make_symbol(&mut ctx, &runtime, name)?;
    let vector = make_simple_vector(&mut ctx, &runtime, &fixnums(0..200))?;
    let past_the_end = ELEMENTS + 200;

    assert_eq!(
        ctx.read_object_words(vector, VECTOR, ELEMENTS..past_the_end + 1),
        Err(ObjectError::Layout)
    );
    for slots in [0..usize::MAX, past_the_end..usize::MAX] {
        assert_eq!(
            ctx.read_object_words(vector, VECTOR, slots),
            Err(ObjectError::Layout)
        );
    }
    assert_eq!(
        ctx.write_object_words(vector, VECTOR, ELEMENTS + 199, fixnums(7..9).into_iter()),
        Err(ObjectError::Layout)
    );
    assert_eq!(
        ctx.read_object_words(vector, VECTOR, ELEMENTS..past_the_end),
        Ok(fixnums(0..200))
    );

    for (object, tag) in [
        (vector, SYMBOL),
        (Word::NIL, VECTOR),
        (Word::fixnum(3), VECTOR),
    ] {
        assert_eq!(
            ctx.read_object_words(object, tag, 0..1),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            ctx.write_object_words(object, tag, 0, std::iter::once(Word::NIL)),
            Err(ObjectError::TypeError)
        );
    }
    assert!(ctx.read_object_words(symbol, SYMBOL, 0..1).is_ok());
    assert_eq!(
        ctx.write_object_words(symbol, SYMBOL, 0, std::iter::once(Word::NIL)),
        Err(ObjectError::TypeError),
        "the function cell of a symbol only takes atomic stores"
    );
    Ok(())
}

#[test]
fn references_written_as_a_range_survive_minor_collections() -> Result<(), ObjectError> {
    const COUNT: usize = 2_000;
    let runtime = Runtime::new()?;
    let mut ctx = registered(&runtime)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    // A vector of this size starts in the old generation, so a minor collection
    // finds the conses only through the cards of the write.
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; COUNT])?;
    with_rooted_slice(&mut ctx, &[Word::NIL; COUNT], |ctx, conses| {
        for (cons, value) in conses.iter_mut().zip(0..) {
            *cons = make_cons(ctx, &runtime, Word::fixnum(value), Word::NIL)?;
        }
        ctx.write_object_words(vector, VECTOR, ELEMENTS, conses.iter().copied())
    })?;

    for _ in 0..3 {
        ctx.collect(false)?;
        for (index, value) in (0..COUNT).zip(0..) {
            let cons = simple_vector_ref(&ctx, vector, index)?;
            assert_eq!(car(&ctx, cons), Ok(Word::fixnum(value)));
        }
    }
    Ok(())
}
