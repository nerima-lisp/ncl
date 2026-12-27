use super::{CHUNK, INITIAL_CHUNK, append, column, contents, head_used};
use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_cons, make_simple_vector,
    make_string, simple_vector_ref, string_offset, widetag,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

fn state(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    count: i64,
    list: Word,
) -> Result<HeapRootedWord, ObjectError> {
    let list = HeapRootedWord::new(ctx, list)?;
    let value = make_simple_vector(ctx, runtime, &[Word::NIL, Word::fixnum(count), list.get()])?;
    HeapRootedWord::new(ctx, value)
}

#[test]
fn invalid_chunk_sizes_and_counts_return_layout() {
    for (count, capacity) in [
        (1, 0),
        (1, INITIAL_CHUNK - 1),
        (1, CHUNK + 1),
        (1, INITIAL_CHUNK + 1),
        (INITIAL_CHUNK - 1, 2 * INITIAL_CHUNK),
        (INITIAL_CHUNK, 2 * INITIAL_CHUNK),
        (INITIAL_CHUNK + 1, INITIAL_CHUNK),
    ] {
        assert_eq!(head_used(count, capacity), Err(ObjectError::Layout));
    }
}

#[test]
fn valid_appends_preserve_output_across_growth() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let state = state(&mut ctx, &runtime, 0, Word::NIL)?;
    let input = vec![Word::character(u32::from('a')); INITIAL_CHUNK + 1];
    append(&mut ctx, &runtime, state.get(), &input)?;
    assert_eq!(simple_vector_ref(&ctx, state.get(), 1)?, Word::fixnum(129));
    assert_eq!(contents(&ctx, state.get())?, vec!['a'; INITIAL_CHUNK + 1]);
    assert_eq!(column(&ctx, state.get())?, INITIAL_CHUNK + 1);
    assert_eq!(head_used(CHUNK - INITIAL_CHUNK + 1, CHUNK), Ok(1));
    Ok(())
}

#[test]
fn malformed_state_and_chunk_return_errors_without_mutation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let value = [Word::character(u32::from('x'))];
    let not_vector = Word::fixnum(7);
    assert_eq!(
        append(&mut ctx, &runtime, not_vector, &value),
        Err(ObjectError::TypeError)
    );
    assert_eq!(contents(&ctx, not_vector), Err(ObjectError::TypeError));
    assert_eq!(column(&ctx, not_vector), Err(ObjectError::TypeError));

    let short = make_simple_vector(&mut ctx, &runtime, &[Word::NIL, Word::fixnum(1)])?;
    let short = HeapRootedWord::new(&mut ctx, short)?;
    assert_eq!(
        append(&mut ctx, &runtime, short.get(), &value),
        Err(ObjectError::TypeError)
    );
    assert_eq!(simple_vector_ref(&ctx, short.get(), 0)?, Word::NIL);
    assert_eq!(simple_vector_ref(&ctx, short.get(), 1)?, Word::fixnum(1));
    assert_eq!(contents(&ctx, short.get()), Err(ObjectError::TypeError));
    assert_eq!(column(&ctx, short.get()), Err(ObjectError::TypeError));

    for list in [Word::NIL, Word::fixnum(7)] {
        let state = state(&mut ctx, &runtime, 1, list)?;
        assert_eq!(
            append(&mut ctx, &runtime, state.get(), &value),
            Err(ObjectError::TypeError)
        );
        assert_eq!(simple_vector_ref(&ctx, state.get(), 0)?, Word::NIL);
        assert_eq!(simple_vector_ref(&ctx, state.get(), 1)?, Word::fixnum(1));
        assert_eq!(simple_vector_ref(&ctx, state.get(), 2)?, list);
        assert_eq!(contents(&ctx, state.get()), Err(ObjectError::TypeError));
        assert_eq!(column(&ctx, state.get()), Err(ObjectError::TypeError));
    }

    let list = make_cons(&mut ctx, &runtime, Word::fixnum(7), Word::NIL)?;
    let list = HeapRootedWord::new(&mut ctx, list)?;
    let state = state(&mut ctx, &runtime, 1, list.get())?;
    assert_eq!(
        append(&mut ctx, &runtime, state.get(), &value),
        Err(ObjectError::TypeError)
    );
    assert_eq!(simple_vector_ref(&ctx, state.get(), 0)?, Word::NIL);
    assert_eq!(simple_vector_ref(&ctx, state.get(), 1)?, Word::fixnum(1));
    assert_eq!(simple_vector_ref(&ctx, state.get(), 2)?, list.get());
    assert_eq!(contents(&ctx, state.get()), Err(ObjectError::TypeError));
    assert_eq!(column(&ctx, state.get()), Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn invalid_count_preserves_chunk_and_position() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let chunk = make_string(&mut ctx, &runtime, &['a'; INITIAL_CHUNK])?;
    let chunk = HeapRootedWord::new(&mut ctx, chunk)?;
    let list = make_cons(&mut ctx, &runtime, chunk.get(), Word::NIL)?;
    let list = HeapRootedWord::new(&mut ctx, list)?;
    let state = state(&mut ctx, &runtime, 129, list.get())?;
    let before = ctx.read_object_words(
        chunk.get(),
        widetag::STRING,
        string_offset::DATA..string_offset::DATA + INITIAL_CHUNK,
    )?;
    assert_eq!(
        append(
            &mut ctx,
            &runtime,
            state.get(),
            &[Word::character(u32::from('x'))]
        ),
        Err(ObjectError::Layout)
    );
    assert_eq!(simple_vector_ref(&ctx, state.get(), 0)?, Word::NIL);
    assert_eq!(simple_vector_ref(&ctx, state.get(), 1)?, Word::fixnum(129));
    assert_eq!(simple_vector_ref(&ctx, state.get(), 2)?, list.get());
    assert_eq!(
        ctx.read_object_words(
            chunk.get(),
            widetag::STRING,
            string_offset::DATA..string_offset::DATA + INITIAL_CHUNK
        )?,
        before
    );
    assert_eq!(contents(&ctx, state.get()), Err(ObjectError::Layout));
    assert_eq!(column(&ctx, state.get()), Err(ObjectError::Layout));
    Ok(())
}

#[test]
fn truncated_chunk_list_is_rejected_without_modifying_append() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let chunk = make_string(&mut ctx, &runtime, &['a'; 2 * INITIAL_CHUNK])?;
    let chunk = HeapRootedWord::new(&mut ctx, chunk)?;
    let list = make_cons(&mut ctx, &runtime, chunk.get(), Word::NIL)?;
    let list = HeapRootedWord::new(&mut ctx, list)?;
    let state = state(&mut ctx, &runtime, 129, list.get())?;
    let before = ctx.read_object_words(
        chunk.get(),
        widetag::STRING,
        string_offset::DATA..string_offset::DATA + 2 * INITIAL_CHUNK,
    )?;
    assert_eq!(contents(&ctx, state.get()), Err(ObjectError::TypeError));
    assert_eq!(column(&ctx, state.get()), Err(ObjectError::TypeError));
    let result = append(
        &mut ctx,
        &runtime,
        state.get(),
        &[Word::character(u32::from('x'))],
    );
    let kind = simple_vector_ref(&ctx, state.get(), 0)?;
    let count = simple_vector_ref(&ctx, state.get(), 1)?;
    let retained = simple_vector_ref(&ctx, state.get(), 2)?;
    let after = ctx.read_object_words(
        chunk.get(),
        widetag::STRING,
        string_offset::DATA..string_offset::DATA + 2 * INITIAL_CHUNK,
    )?;
    assert_eq!(
        (result, kind, count, retained, after == before),
        (
            Err(ObjectError::TypeError),
            Word::NIL,
            Word::fixnum(129),
            list.get(),
            true
        )
    );
    Ok(())
}

#[test]
fn non_character_in_chunk_returns_layout() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let chunk = make_string(&mut ctx, &runtime, &['a'; INITIAL_CHUNK])?;
    let chunk = HeapRootedWord::new(&mut ctx, chunk)?;
    ctx.write_object_words(
        chunk.get(),
        widetag::STRING,
        string_offset::DATA,
        [Word::fixnum(7)].into_iter(),
    )?;
    let list = make_cons(&mut ctx, &runtime, chunk.get(), Word::NIL)?;
    let state = state(&mut ctx, &runtime, 1, list)?;
    assert_eq!(contents(&ctx, state.get()), Err(ObjectError::Layout));
    Ok(())
}
