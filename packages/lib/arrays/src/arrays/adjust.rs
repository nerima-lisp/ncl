use ncl_arrays::{AdjustOptions, adjust_array, array_element_type};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, with_rooted_slice,
};

use super::helpers::{
    array_argument, dimension_values, flatten_initial_contents, keyword_value_positions,
};
use super::make_array_builtin::{
    displacement_offset, element_type_designator, fill_pointer_option,
};

pub(super) fn adjust_array_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    array_argument(ctx, args.required(0)?)?;
    let dimensions = dimension_values(ctx, args.required(1)?)?;
    // Expanding a `:element-type` can run Lisp code, so everything is rooted.
    with_rooted_slice(ctx, args.as_slice(), |ctx, rooted| {
        let (object, options) = match rooted {
            [object, _, options @ ..] => (object, options),
            // check-added-lines: allow(wildcard) the lambda list requires two arguments.
            _ => return Err(ObjectError::TypeError),
        };
        let [
            element_type,
            initial_element,
            initial_contents,
            fill_pointer,
            displaced_to,
            displaced_index_offset,
        ] = keyword_value_positions(
            ctx,
            runtime,
            options,
            [
                "ELEMENT-TYPE",
                "INITIAL-ELEMENT",
                "INITIAL-CONTENTS",
                "FILL-POINTER",
                "DISPLACED-TO",
                "DISPLACED-INDEX-OFFSET",
            ],
        )?;
        if let Some(designator) = element_type.and_then(|index| options.get(index).copied()) {
            let (requested, _) = element_type_designator(ctx, runtime, designator)?;
            if requested != array_element_type(ctx, *object)? {
                return Err(ObjectError::TypeError);
            }
        }
        let option =
            |position: Option<usize>| position.and_then(|index| options.get(index).copied());
        let supplied = |position| option(position).filter(|value| *value != Word::NIL);
        let contents = option(initial_contents)
            .map(|contents| flatten_initial_contents(ctx, contents, &dimensions))
            .transpose()?;
        adjust_array(
            ctx,
            runtime,
            *object,
            &dimensions,
            AdjustOptions {
                initial_element: option(initial_element),
                contents: contents.as_deref(),
                fill_pointer: option(fill_pointer)
                    .map_or(Ok(None), |value| fill_pointer_option(value, &dimensions))?,
                displaced_to: supplied(displaced_to),
                displaced_index_offset: displacement_offset(option(displaced_index_offset))?,
            },
        )
    })
}
