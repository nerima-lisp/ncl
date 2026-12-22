//! Keyword argument parsing shared by the pathname builtins.

use ncl_object::{BuiltinArgs, LispError, ObjectError, ProgramError, Runtime, ThreadContext, Word};

use crate::pathname::keyword_name;

/// Return the leftmost value of each name in `names` from the arguments after `first`.
pub fn keyword_arguments<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    first: usize,
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    let supplied = args.len().saturating_sub(first);
    if !supplied.is_multiple_of(2) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
        return Err(ObjectError::TypeError);
    }
    let mut values = [None; N];
    let mut allow_other_keys = None;
    let mut unknown = false;
    for offset in (first..args.len()).step_by(2) {
        let key = keyword_name(ctx, runtime, args.required(offset)?)?;
        let value = args.required(offset + 1)?;
        if key.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
            continue;
        }
        match names
            .iter()
            .zip(values.iter_mut())
            .find(|(name, _)| key.as_deref() == Some(**name))
        {
            Some((_, slot)) => {
                slot.get_or_insert(value);
            }
            None => unknown = true,
        }
    }
    if unknown && allow_other_keys != Some(true) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    Ok(values)
}
