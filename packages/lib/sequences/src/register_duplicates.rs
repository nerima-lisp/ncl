use super::{
    BuiltinArgs, BuiltinFunctionCaller, MultipleValues, ObjectError, Runtime, Scope, Sequence,
    ThreadContext, Word, domain, keep_result, root_args, word_at, words,
};

pub(super) fn sequence_from_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sequence: Sequence,
    values: &mut [Word], // check-added-lines: allow(index) slice type
) -> Result<Word, ObjectError> {
    match sequence {
        Sequence::List(_) => domain::selection::list_from_values(ctx, runtime, values),
        Sequence::Vector(_) => {
            domain::vector_from(ctx, runtime, ncl_object::ArrayElementType::T, values)
        }
        Sequence::String(_) => domain::make_text(ctx, runtime, values),
        Sequence::Array { element_type, .. } => {
            domain::vector_from(ctx, runtime, element_type, values)
        }
    }
}

pub fn remove_duplicates_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let handles = root_args(&mut scope, args)?;
    let rooted = words(&scope, &handles);
    let (positional, options) =
        domain::selection::parse_options_single(scope.context_mut(), runtime, &rooted)?;
    if positional.len() != 1 {
        return Err(ObjectError::TypeError);
    }
    let sequence = *positional.first().ok_or(ObjectError::TypeError)?;
    let sequence_type = domain::selection::object_sequence(scope.context_mut(), sequence)?;
    let items = domain::selection::sequence_values(scope.context_mut(), sequence_type)?;
    let mut caller = BuiltinFunctionCaller;
    let mut result = domain::selection::remove_duplicates(
        scope.context_mut(),
        runtime,
        &mut caller,
        &items,
        options,
    )?;
    let sequence = word_at(&scope, &handles, 0)?;
    let sequence_type = domain::selection::object_sequence(scope.context_mut(), sequence)?;
    let result = sequence_from_values(scope.context_mut(), runtime, sequence_type, &mut result)?;
    values.clear();
    keep_result(&mut scope, Ok(result))
}
