//! The one host file that a pathname designator names.

use std::path::PathBuf;

use ncl_object::{BuiltinArgs, ObjectError, Runtime, ThreadContext, Word};

use crate::designator::pathname_from_designator;
use crate::file_operations::invalid_path;
use crate::pathname::{current_directory, path_from_word, pathname_from_path, resolve_pathname};
use crate::wild_operations::designator_components;

/// Resolve the designator of an operation that needs one file, so no wild pathname.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname, and `FILE-ERROR` for a wild
/// pathname or a logical one that no translation applies to.
pub fn resolve_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<PathBuf, ObjectError> {
    if designator_components(ctx, runtime, args.required(0)?)?.is_wild() {
        return Err(invalid_path(ctx, args.required(0)?));
    }
    resolve_pathname(ctx, runtime, args.required(0)?)
}

/// The host path of the file an opening operation names, and the pathname its stream keeps.
///
/// Later operations on the stream must name the same file whatever the defaults are, so a
/// designator is kept as it is only when it names an absolute path by itself.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname, and `FILE-ERROR` for a wild
/// pathname or a logical one that no translation applies to.
pub fn opened_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<(PathBuf, Word), ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    if path_from_word(ctx, runtime, args.required(0)?)?.is_absolute() {
        let pathname = pathname_from_designator(ctx, runtime, args.required(0)?)?;
        return Ok((path, pathname));
    }
    let path = current_directory()?.join(path);
    let pathname = pathname_from_path(ctx, runtime, &path)?;
    Ok((path, pathname))
}
