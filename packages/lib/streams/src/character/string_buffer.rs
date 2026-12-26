use super::{
    ObjectError, Runtime, ThreadContext, Word, car, cdr, make_cons, make_string, position,
    set_position, simple_vector_ref, simple_vector_set, with_root,
};
use ncl_object::{string_offset, widetag};

const CHUNK: usize = 65_536;

pub(super) fn append(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut state: Word,
    words: &[Word],
) -> Result<(), ObjectError> {
    with_root(ctx, &mut state, |ctx, state| {
        let mut offset = 0;
        while offset < words.len() {
            let count = position(ctx, *state, 1)?;
            let used = count % CHUNK;
            let chunk = if used == 0 {
                let mut chunk = make_string(ctx, runtime, &vec!['\0'; CHUNK])?;
                with_root(ctx, &mut chunk, |ctx, chunk| {
                    let list = simple_vector_ref(ctx, *state, 2)?;
                    let next = make_cons(ctx, runtime, *chunk, list)?;
                    simple_vector_set(ctx, *state, 2, next)?;
                    Ok(*chunk)
                })?
            } else {
                car(ctx, simple_vector_ref(ctx, *state, 2)?)?
            };
            let amount = (CHUNK - used).min(words.len() - offset);
            let next_count = count.checked_add(amount).ok_or(ObjectError::Layout)?;
            i64::try_from(next_count).map_err(|_| ObjectError::Layout)?;
            let values = words
                .get(offset..offset + amount)
                .ok_or(ObjectError::Layout)?;
            ctx.write_object_words(
                chunk,
                widetag::STRING,
                string_offset::DATA + used,
                values.iter().copied(),
            )?;
            set_position(ctx, *state, 1, next_count)?;
            offset += amount;
        }
        Ok(())
    })
}

pub(super) fn contents(ctx: &ThreadContext, state: Word) -> Result<Vec<char>, ObjectError> {
    let count = position(ctx, state, 1)?;
    let mut remaining = count;
    let mut list = simple_vector_ref(ctx, state, 2)?;
    let mut chunks = Vec::new();
    while remaining > 0 {
        let used = if remaining % CHUNK == 0 {
            CHUNK
        } else {
            remaining % CHUNK
        };
        let chunk = car(ctx, list)?;
        chunks.push(ctx.read_object_words(
            chunk,
            widetag::STRING,
            string_offset::DATA..string_offset::DATA + used,
        )?);
        list = cdr(ctx, list)?;
        remaining -= used;
    }
    let mut result = Vec::with_capacity(count);
    for chunk in chunks.into_iter().rev() {
        for word in chunk {
            result.push(
                word.as_character()
                    .and_then(char::from_u32)
                    .ok_or(ObjectError::Layout)?,
            );
        }
    }
    Ok(result)
}

pub(super) fn column(ctx: &ThreadContext, state: Word) -> Result<usize, ObjectError> {
    let count = position(ctx, state, 1)?;
    let mut remaining = count;
    let mut list = simple_vector_ref(ctx, state, 2)?;
    let mut column = 0;
    while remaining > 0 {
        let used = if remaining % CHUNK == 0 {
            CHUNK
        } else {
            remaining % CHUNK
        };
        let words = ctx.read_object_words(
            car(ctx, list)?,
            widetag::STRING,
            string_offset::DATA..string_offset::DATA + used,
        )?;
        for word in words.into_iter().rev() {
            if word == Word::character(u32::from('\n')) {
                return Ok(column);
            }
            column += 1;
        }
        list = cdr(ctx, list)?;
        remaining -= used;
    }
    Ok(column)
}
