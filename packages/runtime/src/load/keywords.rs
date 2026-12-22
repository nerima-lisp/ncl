//! `&key` arguments of `LOAD` and `COMPILE-FILE`.

use ncl_object::{
    BuiltinArgs, LispError, ObjectError, ProgramError, Runtime as ObjectRuntime, ThreadContext,
    Word,
};

use super::keyword_name;

/// The values of `names` among the arguments after the first one.
///
/// The leftmost occurrence of a keyword wins, and `:ALLOW-OTHER-KEYS` admits
/// keywords outside `names` (CLHS 3.4.1.4). The words are not rooted: consume
/// them before the next allocation.
///
/// # Errors
/// Signals `PROGRAM-ERROR` for an unknown keyword or an odd argument count.
pub fn keyword_arguments<const N: usize>(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    let mut found = [None; N];
    let mut allow_other_keys = None;
    let mut unknown = false;
    for index in (1..args.len()).step_by(2) {
        let keyword = args.get(index).ok_or(ObjectError::Layout)?;
        let Some(value) = args.get(index + 1) else {
            return Err(program_error(ctx, ProgramError::OddKeywordArguments));
        };
        let name = keyword_name(ctx, object, keyword)?;
        if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
            continue;
        }
        let slot = name
            .and_then(|name| names.iter().position(|candidate| *candidate == name))
            .and_then(|position| found.get_mut(position));
        match slot {
            Some(slot) => {
                slot.get_or_insert(value);
            }
            None => unknown = true,
        }
    }
    if unknown && allow_other_keys != Some(true) {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    }
    Ok(found)
}

const fn program_error(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}
