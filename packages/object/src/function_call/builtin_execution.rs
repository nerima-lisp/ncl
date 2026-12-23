use super::publish_values::publish_builtin_values;
use crate::{
    BuiltinArgs, BuiltinImplementation, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

pub(super) fn call_nested_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    values: &mut MultipleValues,
    implementation: BuiltinImplementation,
) -> Result<Word, ObjectError> {
    // Heap roots, because a nested evaluation leaves newer roots on the thread stack.
    let result = crate::with_heap_rooted_slice(ctx, args, |ctx, rooted| {
        let original: Vec<Word> = rooted.iter().map(crate::HeapRootedWord::get).collect();
        let slots: Vec<_> = rooted.iter().map(crate::HeapRootedWord::slot).collect();
        let builtin_args = BuiltinArgs::from_rooted(&original, &slots);
        let adapted = if let Some(adapter) = implementation.keyword_adapter {
            adapter(&builtin_args)?
        } else {
            original
        };
        crate::with_heap_rooted_slice(ctx, &adapted, |ctx, rooted_adapted| {
            let callback_args: Vec<Word> = rooted_adapted
                .iter()
                .map(crate::HeapRootedWord::get)
                .collect();
            let slots: Vec<_> = rooted_adapted
                .iter()
                .map(crate::HeapRootedWord::slot)
                .collect();
            let callback_args = BuiltinArgs::from_rooted(&callback_args, &slots);
            Ok((implementation.function)(
                ctx,
                runtime,
                &callback_args,
                values,
            ))
        })
    })
    .and_then(|result| result);
    let pending_errors = ctx.take_pending_runtime_errors();
    if pending_errors.native.is_some() {
        values.clear();
        ctx.set_values(&[]);
        return Err(ObjectError::Layout);
    }
    if let Some(error) = pending_errors.lisp
        && let Some(converter) = runtime.lisp_error_converter()
    {
        let converted = converter(ctx, runtime, error);
        let converted_errors = ctx.take_pending_runtime_errors();
        let condition = converted?;
        ctx.set_pending_condition(condition);
        if converted_errors.native.is_some() {
            return Err(ObjectError::Layout);
        }
        if let Some(error) = converted_errors.object {
            return Err(error);
        }
    } else if let Some(error) = pending_errors.lisp {
        ctx.set_pending_lisp_error(error);
    }
    let result = pending_errors.object.map_or(result, Err);
    publish_builtin_values(ctx, &result, values);
    result
}
