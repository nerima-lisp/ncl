use super::{ObjectError, Runtime, Sequence, ThreadContext, Word, scope_rooted_slice};
use ncl_object::make_cons;

#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the rooting scope rewrites sequence values if allocation moves them"
)]
pub fn list_from_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &mut [Word], // check-added-lines: allow(index) slice type
) -> Result<Word, ObjectError> {
    scope_rooted_slice(ctx, values, |ctx, rooted_values| {
        let mut result = Word::NIL;
        for value in rooted_values.iter().rev().map(std::cell::Cell::get) {
            result = make_cons(ctx, runtime, value, result)?;
        }
        Ok(result)
    })
}

pub fn object_sequence(ctx: &ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    super::super::sequence_value(ctx, word)
}
