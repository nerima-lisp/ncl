use super::{
    ObjectError, POSITION, ThreadContext, Word, position, set_position, simple_vector_ref,
    simple_vector_set,
};

pub fn stdin_octet(ctx: &mut ThreadContext, state: Word) -> Result<Option<u8>, ObjectError> {
    let pending = simple_vector_ref(ctx, state, 2)?;
    if pending != Word::NIL {
        let character = pending
            .as_character()
            .and_then(char::from_u32)
            .ok_or(ObjectError::Layout)?;
        let offset = position(ctx, state, 3)?;
        let mut bytes = [0_u8; 4];
        let encoded = character.encode_utf8(&mut bytes).as_bytes();
        let byte = *encoded.get(offset).ok_or(ObjectError::Layout)?;
        if offset + 1 == encoded.len() {
            simple_vector_set(ctx, state, 2, Word::NIL)?;
            set_position(ctx, state, 3, 0)?;
        } else {
            set_position(ctx, state, 3, offset + 1)?;
        }
        let pos = position(ctx, state, POSITION)?;
        set_position(ctx, state, POSITION, pos.saturating_add(1))?;
        return Ok(Some(byte));
    }
    let mut byte = [0_u8; 1];
    let count =
        std::io::Read::read(&mut std::io::stdin(), &mut byte).map_err(|_| ObjectError::Layout)?;
    if count == 0 {
        return Ok(None);
    }
    let pos = position(ctx, state, POSITION)?;
    set_position(ctx, state, POSITION, pos.saturating_add(1))?;
    let [value] = byte;
    Ok(Some(value))
}
