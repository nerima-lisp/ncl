//! Basic destructive sequence updates.

use std::collections::HashSet;

use crate::domain::keywords::{Keywords, parse_keywords};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinImplementation, BuiltinName, LambdaList, Local,
    MultipleValues, ObjectError, Parameter, ParameterType, Runtime, Scope, Sequence, ThreadContext,
    Word,
};

use super::selection::sequence_values;

const fn parameter(name: &'static str, ty: ParameterType) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty,
    }
}

const SEQ: Parameter = parameter("sequence", ParameterType::Sequence);
const ITEM: Parameter = parameter("item", ParameterType::Any);
const START: Parameter = parameter("start", ParameterType::Fixnum);
const END: Parameter = parameter("end", ParameterType::Fixnum);
const RANGE_KEYS: &[Parameter] = &[START, END];
const REPLACE_KEYS: &[Parameter] = &[
    parameter("start1", ParameterType::Any),
    parameter("end1", ParameterType::Any),
    parameter("start2", ParameterType::Any),
    parameter("end2", ParameterType::Any),
];

#[derive(Clone, Copy, Default)]
struct Options {
    start: usize,
    end: Option<usize>,
}

fn list_word(list: ncl_object::List) -> Word {
    match list {
        ncl_object::List::Nil => Word::NIL,
        ncl_object::List::Cons(value) => value.into(),
    }
}

fn sequence(ctx: &mut ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    super::sequence_argument(ctx, word)
}

fn bounds(options: Options, length: usize) -> Result<(usize, usize), ObjectError> {
    let end = options.end.unwrap_or(length);
    if options.start > end || end > length {
        return Err(ObjectError::TypeError);
    }
    Ok((options.start, end))
}

fn character(value: Word) -> Result<char, ObjectError> {
    value
        .as_character()
        .and_then(char::from_u32)
        .ok_or(ObjectError::TypeError)
}

pub(super) fn set_value(
    ctx: &mut ThreadContext,
    sequence: Sequence,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    match sequence {
        Sequence::List(list) => {
            let mut cursor = list_word(list);
            for _ in 0..index {
                cursor = ncl_object::cdr(ctx, cursor)?;
            }
            ncl_object::rplaca(ctx, cursor, value)?;
        }
        Sequence::Vector(vector) => {
            ncl_object::simple_vector_set(ctx, vector.into(), index, value)?;
        }
        Sequence::String(string) => {
            ncl_object::string_set(ctx, string.into(), index, character(value)?)?;
        }
        Sequence::Array { object, .. } => {
            ncl_arrays::array_row_major_set(ctx, object, index, value)?;
        }
    }
    Ok(())
}

fn index(value: Word) -> Result<usize, ObjectError> {
    usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)
}

/// The `[start, end)` range named by a pair of keywords; `:end nil` is the length.
fn range(keywords: &Keywords, start: &str, end: &str) -> Result<Options, ObjectError> {
    Ok(Options {
        start: keywords.get(start).map(index).transpose()?.unwrap_or(0),
        end: keywords
            .get(end)
            .filter(|end| *end != Word::NIL)
            .map(index)
            .transpose()?,
    })
}

fn fill_callback(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let [target, item, pairs @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let keywords = parse_keywords(ctx, runtime, pairs, &["START", "END"])?;
    let options = range(&keywords, "START", "END")?;
    let sequence = sequence(ctx, *target)?;
    let length = sequence_values(ctx, sequence)?.len();
    let (start, end) = bounds(options, length)?;
    for index in start..end {
        set_value(ctx, sequence, index, *item)?;
    }
    Ok(*target)
}

fn replace_callback(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let [destination_word, source_word, pairs @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let keywords = parse_keywords(ctx, runtime, pairs, &["START1", "END1", "START2", "END2"])?;
    let destination_options = range(&keywords, "START1", "END1")?;
    let source_options = range(&keywords, "START2", "END2")?;
    let destination = sequence(ctx, *destination_word)?;
    let source = sequence(ctx, *source_word).and_then(|source| sequence_values(ctx, source))?;
    let length = sequence_values(ctx, destination)?.len();
    let (start, end) = bounds(destination_options, length)?;
    let (source_start, source_end) = bounds(source_options, source.len())?;
    for (offset, value) in source
        .into_iter()
        .skip(source_start)
        .take((source_end - source_start).min(end - start))
        .enumerate()
    {
        set_value(ctx, destination, start + offset, value)?;
    }
    Ok(*destination_word)
}

/// Store `value` at every index in `selected`, walking the sequence once.
pub fn replace_selected(
    ctx: &mut ThreadContext,
    target: Word,
    selected: &HashSet<usize>,
    value: Word,
) -> Result<(), ObjectError> {
    match sequence(ctx, target)? {
        Sequence::List(list) => {
            let mut cursor = list_word(list);
            let mut index = 0;
            while cursor != Word::NIL {
                if selected.contains(&index) {
                    ncl_object::rplaca(ctx, cursor, value)?;
                }
                cursor = ncl_object::cdr(ctx, cursor)?;
                index += 1;
            }
        }
        other => {
            for &index in selected {
                set_value(ctx, other, index, value)?;
            }
        }
    }
    Ok(())
}

fn entry_callback(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    replace: bool,
) -> Result<Word, ObjectError> {
    let result = if replace {
        replace_callback(ctx, runtime, args)
    } else {
        fill_callback(ctx, runtime, args)
    }?;
    values.clear();
    Ok(result)
}

fn fill_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let result = entry_callback(scope.context_mut(), runtime, args, values, false)?;
    let result_handle = scope.root::<Word>(Local::from_word(result));
    Ok(scope.get(result_handle).as_word())
}

fn replace_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let result = entry_callback(scope.context_mut(), runtime, args, values, true)?;
    let result_handle = scope.root::<Word>(Local::from_word(result));
    Ok(scope.get(result_handle).as_word())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "adapted builtins use a fallible callback signature even when this transform cannot fail"
)]
fn pass(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    Ok(args.as_slice().to_vec())
}

/// Build the shared descriptor for destructive sequence operations.
const fn descriptor(required: &'static [Parameter]) -> Builtin {
    Builtin {
        lambda_list: LambdaList::new(required, &[], None, RANGE_KEYS, true),
        convention: BuiltinConvention::Adapted,
    }
}

pub fn fill_implementation() -> BuiltinImplementation {
    BuiltinImplementation::adapted(descriptor(&[SEQ, ITEM]), fill_entry, pass)
}

pub fn replace_implementation() -> BuiltinImplementation {
    BuiltinImplementation::adapted(
        Builtin {
            lambda_list: LambdaList::with_keys(&[SEQ, SEQ], REPLACE_KEYS, true),
            convention: BuiltinConvention::Adapted,
        },
        replace_entry,
        pass,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_accepts_only_valid_character_words() {
        assert_eq!(character(Word::character(u32::from('λ'))), Ok('λ'));
        assert_eq!(character(Word::fixnum(65)), Err(ObjectError::TypeError));
    }
}
