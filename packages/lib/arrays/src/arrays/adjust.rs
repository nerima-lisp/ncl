use ncl_arrays::{AdjustOptions, adjust_array, array_element_type};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, with_rooted_slice,
};

use super::helpers::{dimension_values, flatten_initial_contents};
use super::make_array_builtin::{element_type_designator, fill_pointer_option};
use super::symbol_text;

pub(super) fn adjust_array_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let dimensions = dimension_values(ctx, args.required(1)?)?;
    let options = args.as_slice().get(2..).ok_or(ObjectError::TypeError)?;
    if !options.len().is_multiple_of(2) {
        return Err(ObjectError::TypeError);
    }
    // Expanding a `:element-type` can run Lisp code, so everything is rooted.
    with_rooted_slice(ctx, args.as_slice(), |ctx, rooted| {
        let mut initial_element = None;
        let mut displaced_to = None;
        let mut fill_pointer = None;
        let mut displaced_index_offset = 0;
        let mut contents = None;
        let mut allow_other_keys = false;
        let mut unknown_key = false;
        // Right to left, so the leftmost of repeated keywords wins.
        for index in (2..rooted.len()).step_by(2).rev() {
            let (Some(key), Some(value)) = (rooted.get(index), rooted.get(index + 1)) else {
                return Err(ObjectError::TypeError);
            };
            match symbol_text(ctx, *key)?
                .to_ascii_uppercase()
                .trim_start_matches(':')
            {
                "ELEMENT-TYPE" => {
                    let (requested, _) = element_type_designator(ctx, runtime, *value)?;
                    let object = *rooted.first().ok_or(ObjectError::TypeError)?;
                    if requested != array_element_type(ctx, object)? {
                        return Err(ObjectError::TypeError);
                    }
                }
                "INITIAL-ELEMENT" => initial_element = Some(index + 1),
                "INITIAL-CONTENTS" => contents = Some(index + 1),
                "FILL-POINTER" => {
                    fill_pointer = fill_pointer_option(*value, &dimensions)?;
                }
                "DISPLACED-TO" => {
                    displaced_to = (*value != Word::NIL).then_some(index + 1);
                }
                "DISPLACED-INDEX-OFFSET" => {
                    displaced_index_offset =
                        usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                            .map_err(|_| ObjectError::TypeError)?;
                }
                "ALLOW-OTHER-KEYS" => allow_other_keys = *value != Word::NIL,
                // check-added-lines: allow(wildcard) unknown keyword names are rejected below.
                _ => unknown_key = true,
            }
        }
        if unknown_key && !allow_other_keys {
            return Err(ObjectError::TypeError);
        }
        let argument = |index: usize| rooted.get(index).copied();
        let contents = contents
            .and_then(argument)
            .map(|contents| flatten_initial_contents(ctx, contents, &dimensions))
            .transpose()?;
        let object = argument(0).ok_or(ObjectError::TypeError)?;
        adjust_array(
            ctx,
            runtime,
            object,
            &dimensions,
            AdjustOptions {
                initial_element: initial_element.and_then(argument),
                contents: contents.as_deref(),
                fill_pointer,
                displaced_to: displaced_to.and_then(argument),
                displaced_index_offset,
            },
        )
    })
}
