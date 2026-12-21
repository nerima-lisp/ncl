use super::{
    BuiltinArgs, BuiltinFunctionCaller, MultipleValues, ObjectError, Runtime, Scope, ThreadContext,
    Word, callback_word, domain, keep_result, list_map_entry, order_set_entry, root_args,
    selection_parse, sequence_arg, word_at, words,
};
use ncl_object::{ObjectRef, classify_object, string_length, string_ref, symbol_name};

/// Parse the `:key`, `:initial-value`, `:from-end`, `:start`, and `:end`
/// keyword arguments that trail REDUCE's required function and sequence.
fn parse_reduce_options(
    ctx: &ThreadContext,
    args: &[Word],
) -> Result<domain::higher_order::ReduceOptions, ObjectError> {
    let mut options = domain::higher_order::ReduceOptions::default();
    if !args.len().is_multiple_of(2) {
        return Err(ObjectError::TypeError);
    }
    let mut index = 0;
    while index < args.len() {
        let key_word = *args.get(index).ok_or(ObjectError::Layout)?;
        let ObjectRef::Symbol(symbol) = classify_object(ctx, key_word) else {
            return Err(ObjectError::TypeError);
        };
        let name = symbol_name(ctx, symbol)?;
        let name = (0..string_length(ctx, name)?)
            .map(|i| string_ref(ctx, name, i))
            .collect::<Result<String, _>>()?
            .to_ascii_uppercase();
        let value = *args.get(index + 1).ok_or(ObjectError::TypeError)?;
        match name.as_str() {
            "KEY" => options.key = (value != Word::NIL).then_some(value),
            "INITIAL-VALUE" => options.initial_value = Some(value),
            "FROM-END" => options.from_end = value != Word::NIL,
            "START" => {
                options.start = usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                    .map_err(|_| ObjectError::TypeError)?;
            }
            "END" => {
                options.end = if value == Word::NIL {
                    None
                } else {
                    Some(
                        usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                            .map_err(|_| ObjectError::TypeError)?,
                    )
                };
            }
            _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown REDUCE keywords
        }
        index += 2;
    }
    Ok(options)
}
#[derive(Clone, Copy)]
enum SelectionMatcher {
    Item,
    Predicate { negate: bool },
}

fn selection_transform(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    has_replacement: bool,
    matcher: SelectionMatcher,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let handles = root_args(&mut scope, args)?;
    let rooted = words(&scope, &handles);
    let offset = usize::from(has_replacement);
    let (positional, options) = rooted
        .get(offset..)
        .ok_or(ObjectError::TypeError)
        .and_then(|args| selection_parse(scope.context_mut(), runtime, args))?;
    let [probe, sequence, ..] = positional.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let sequence_type = domain::selection::object_sequence(scope.context(), *sequence)?;
    let mut items = domain::selection::sequence_values(scope.context(), sequence_type)?;
    let mut caller = BuiltinFunctionCaller;
    let indices = match matcher {
        SelectionMatcher::Item => domain::selection::matching_indices(
            scope.context_mut(),
            runtime,
            &mut caller,
            &mut items,
            *probe,
            options,
        ),
        SelectionMatcher::Predicate { negate } => domain::selection::matching_indices_if(
            scope.context_mut(),
            runtime,
            &mut caller,
            &mut items,
            *probe,
            options,
            negate,
        ),
    }?;
    let selected = indices
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    let sequence = word_at(&scope, &handles, offset + 1)?;
    let sequence_type = domain::selection::object_sequence(scope.context(), sequence)?;
    let items = domain::selection::sequence_values(scope.context(), sequence_type)?;
    let replacement = if has_replacement {
        Some(word_at(&scope, &handles, 0)?)
    } else {
        None
    };
    let mut result = items
        .into_iter()
        .enumerate()
        .filter_map(|(index, value)| {
            if selected.contains(&index) {
                replacement
            } else {
                Some(value)
            }
        })
        .collect::<Vec<_>>();
    values.clear();
    let result = super::register_duplicates::sequence_from_values(
        scope.context_mut(),
        runtime,
        sequence_type,
        &mut result,
    );
    keep_result(&mut scope, result)
}

pub(super) fn selection_transform_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    replacement: Option<Word>,
) -> Result<Word, ObjectError> {
    selection_transform(
        ctx,
        runtime,
        args,
        values,
        replacement.is_some(),
        SelectionMatcher::Item,
    )
}
pub fn reduce_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let handles = root_args(&mut scope, args)?;
    let function = word_at(&scope, &handles, 0)?;
    let sequence_word = word_at(&scope, &handles, 1)?;
    let sequence = sequence_arg(scope.context(), sequence_word)?;
    callback_word(scope.context(), function)?;
    let rooted = words(&scope, &handles);
    let options = parse_reduce_options(
        scope.context(),
        rooted.get(2..).ok_or(ObjectError::TypeError)?,
    )?;
    let mut caller = BuiltinFunctionCaller;
    let result = domain::higher_order::reduce(
        scope.context_mut(),
        runtime,
        function,
        sequence,
        options,
        &mut caller,
    );
    values.clear();
    keep_result(&mut scope, result)
}

pub fn selection_transform_if_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    has_replacement: bool,
    negate: bool,
) -> Result<Word, ObjectError> {
    selection_transform(
        ctx,
        runtime,
        args,
        values,
        has_replacement,
        SelectionMatcher::Predicate { negate },
    )
}
pub fn remove_if_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    selection_transform_if_entry(ctx, runtime, args, values, false, false)
}
pub fn remove_if_not_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    selection_transform_if_entry(ctx, runtime, args, values, false, true)
}
pub fn substitute_if_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    selection_transform_if_entry(ctx, runtime, args, values, true, false)
}
pub fn substitute_if_not_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    selection_transform_if_entry(ctx, runtime, args, values, true, true)
}

pub fn set_difference_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(
        ctx,
        runtime,
        args,
        values,
        domain::order_sets::set_difference,
    )
}
pub fn set_exclusive_or_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(
        ctx,
        runtime,
        args,
        values,
        domain::order_sets::set_exclusive_or,
    )
}
pub fn subsetp_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(ctx, runtime, args, values, domain::order_sets::subsetp)
}
pub fn adjoin_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(ctx, runtime, args, values, domain::order_sets::adjoin)
}
pub fn assoc_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(ctx, runtime, args, values, domain::order_sets::assoc)
}
pub fn rassoc_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(ctx, runtime, args, values, domain::order_sets::rassoc)
}
pub fn member_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    order_set_entry(ctx, runtime, args, values, domain::order_sets::member)
}
pub fn maplist_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    list_map_entry(ctx, runtime, args, values, domain::higher_order::maplist)
}
pub fn mapl_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    list_map_entry(ctx, runtime, args, values, domain::higher_order::mapl)
}
pub fn mapcan_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    list_map_entry(ctx, runtime, args, values, domain::higher_order::mapcan)
}
pub fn mapcon_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    list_map_entry(ctx, runtime, args, values, domain::higher_order::mapcon)
}
