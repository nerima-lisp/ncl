//! `NCL-FFI::POSIX-GETENV`, the process environment as C `getenv` reads it.

use ncl_arrays::{array_row_major_ref, is_string, vector_length};
use ncl_object::{
    BuiltinArgs, BuiltinName, MultipleValues, ObjectError, Parameter, ParameterType, Runtime,
    ThreadContext, Word, make_string,
};

use super::register_direct;

const NAME_PARAMETERS: &[Parameter] = &[Parameter {
    name: BuiltinName::new("NAME"),
    ty: ParameterType::Any,
}];

pub(super) fn install(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_direct(
        runtime,
        ctx,
        "POSIX-GETENV",
        1,
        NAME_PARAMETERS,
        posix_getenv,
    )
}

/// Return the variable's value, or `NIL` when the environment does not have it.
/// No variable name contains `=`, though C `getenv` may match one as a prefix of
/// an entry. Bytes that are not UTF-8 read as U+FFFD.
fn posix_getenv(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    if !is_string(ctx, name) {
        return Err(ObjectError::TypeError);
    }
    let name = (0..vector_length(ctx, name)?)
        .map(|index| {
            array_row_major_ref(ctx, name, index)?
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<String, _>>()?;
    if name.contains('=') {
        return Ok(Word::NIL);
    }
    std::env::var_os(name).map_or(Ok(Word::NIL), |value| {
        make_string(
            ctx,
            runtime,
            &value.to_string_lossy().chars().collect::<Vec<_>>(),
        )
    })
}
