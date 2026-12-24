use ncl_conditions::index_type_error;

use super::{ObjectError, Runtime, ThreadContext, Word};

/// After a failed element access, name the subscript outside its dimension. `bounds` lists the dimensions the subscripts index into.
pub(super) fn diagnose_access<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    bounds: &[usize],
    subscripts: &[Word],
    result: Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    if !matches!(result, Err(ObjectError::TypeError)) {
        return result;
    }
    let outside = bounds.iter().zip(subscripts).find(|(bound, subscript)| {
        subscript
            .as_fixnum()
            .and_then(|index| usize::try_from(index).ok())
            .is_none_or(|index| index >= **bound)
    });
    match outside {
        Some((&bound, &subscript)) => Err(index_type_error(ctx, runtime, subscript, bound)),
        None => result,
    }
}
