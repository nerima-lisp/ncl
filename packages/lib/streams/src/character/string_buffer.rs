use super::{
    ObjectError, Runtime, ThreadContext, Word, car, cdr, make_cons, make_string, position,
    set_position, simple_vector_ref, simple_vector_set, string_length, with_root,
};
use ncl_object::{string_offset, widetag};

const INITIAL_CHUNK: usize = 128;
const CHUNK: usize = 65_536;

#[cfg(test)]
mod tests;

fn head_used(count: usize, capacity: usize) -> Result<usize, ObjectError> {
    if !(INITIAL_CHUNK..=CHUNK).contains(&capacity) || !capacity.is_power_of_two() {
        return Err(ObjectError::Layout);
    }
    let before = capacity - INITIAL_CHUNK;
    let after = count.checked_sub(before).ok_or(ObjectError::Layout)?;
    if after == 0 {
        return Err(ObjectError::Layout);
    }
    if capacity == CHUNK {
        Ok((after - 1) % capacity + 1)
    } else if after <= capacity {
        Ok(after)
    } else {
        Err(ObjectError::Layout)
    }
}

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
            let (used, capacity, allocate) = if count == 0 {
                (0, INITIAL_CHUNK, true)
            } else {
                let list = simple_vector_ref(ctx, *state, 2)?;
                let chunk = car(ctx, list)?;
                let capacity = string_length(ctx, chunk)?;
                let used = head_used(count, capacity)?;
                if used == capacity {
                    (0, capacity.saturating_mul(2).min(CHUNK), true)
                } else {
                    (used, capacity, false)
                }
            };
            let chunk = if allocate {
                let mut chunk = make_string(ctx, runtime, &vec!['\0'; capacity])?;
                with_root(ctx, &mut chunk, |ctx, chunk| {
                    let list = simple_vector_ref(ctx, *state, 2)?;
                    let next = make_cons(ctx, runtime, *chunk, list)?;
                    simple_vector_set(ctx, *state, 2, next)?;
                    Ok(*chunk)
                })?
            } else {
                car(ctx, simple_vector_ref(ctx, *state, 2)?)?
            };
            let amount = (capacity - used).min(words.len() - offset);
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
        let chunk = car(ctx, list)?;
        let used = head_used(remaining, string_length(ctx, chunk)?)?;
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
        let chunk = car(ctx, list)?;
        let used = head_used(remaining, string_length(ctx, chunk)?)?;
        let mut end = used;
        let mut window = 1_usize;
        while end > 0 {
            let start = end.saturating_sub(window);
            let words = ctx.read_object_words(
                chunk,
                widetag::STRING,
                string_offset::DATA + start..string_offset::DATA + end,
            )?;
            for word in words.into_iter().rev() {
                if word == Word::character(u32::from('\n')) {
                    return Ok(column);
                }
                column += 1;
            }
            end = start;
            window = window.saturating_mul(2).min(CHUNK);
        }
        list = cdr(ctx, list)?;
        remaining -= used;
    }
    Ok(column)
}
