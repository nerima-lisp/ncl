//! Reading and validating `DEFPACKAGE` options.

use ncl_object::{LispError, ObjectError, ObjectRef, ProgramError, ThreadContext, Word};

use super::{Result, held_value};

/// Record a `PROGRAM-ERROR` for a malformed DEFPACKAGE form.
const fn program_error(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

/// Store the one value of an option that may appear only once.
pub(super) const fn single_option(
    ctx: &mut ThreadContext,
    slot: &mut Option<usize>,
    indexes: &[usize],
) -> Result<()> {
    let &[index] = indexes else {
        return Err(ObjectError::TypeError);
    };
    if slot.replace(index).is_some() {
        return Err(program_error(ctx));
    }
    Ok(())
}

/// Reject a name given to two of `:shadow`, `:intern`, `:import-from` and
/// `:shadowing-import-from`, or to both `:export` and `:intern`.
pub(super) fn ensure_disjoint_names(
    ctx: &mut ThreadContext,
    held: &[Word],
    [shadowed, interned, imported, shadowing_imported]: [&[usize]; 4],
    exported: &[usize],
) -> Result<()> {
    let names = |indexes: &[usize]| -> Result<Vec<String>> {
        indexes
            .iter()
            .map(|index| designator_text(ctx, held_value(held, *index)?))
            .collect()
    };
    let shares = |left: &[String], right: &[String]| left.iter().any(|name| right.contains(name));
    let groups = [shadowed, interned, imported, shadowing_imported]
        .into_iter()
        .map(names)
        .collect::<Result<Vec<_>>>()?;
    let interned = names(interned)?;
    let overlapping = groups.iter().enumerate().any(|(position, group)| {
        groups
            .iter()
            .skip(position + 1)
            .any(|other| shares(group, other))
    }) || shares(&names(exported)?, &interned);
    if overlapping {
        return Err(program_error(ctx));
    }
    Ok(())
}

/// The text of a string designator.
pub(super) fn designator_text(ctx: &ThreadContext, word: Word) -> Result<String> {
    let characters = match ncl_object::classify_object(ctx, word) {
        ObjectRef::Symbol(_) => ncl_arrays::string_text(ctx, ncl_object::symbol_name(ctx, word)?)?,
        ObjectRef::Character(code) => char::from_u32(code).map(|character| vec![character]),
        // check-added-lines: allow(wildcard) every remaining object is a string or a type error.
        _ => ncl_arrays::string_text(ctx, word)?,
    };
    characters
        .map(|characters| characters.into_iter().collect())
        .ok_or(ObjectError::TypeError)
}
