//! Basic destructive sequence updates.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinImplementation, BuiltinName, LambdaList,
    LispError, Local, MultipleValues, ObjectError, ObjectRef, Parameter, ParameterType,
    ProgramError, Runtime, Scope, Sequence, ThreadContext, Word,
};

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

fn sequence(ctx: &ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    super::sequence_value(ctx, word)
}

fn values(ctx: &ThreadContext, sequence: Sequence) -> Result<Vec<Word>, ObjectError> {
    let mut result = Vec::new();
    match sequence {
        Sequence::List(list) => {
            let mut cursor = list_word(list);
            while cursor != Word::NIL {
                if !cursor.is_cons() {
                    return Err(ObjectError::TypeError);
                }
                result.push(ncl_object::car(ctx, cursor)?);
                cursor = ncl_object::cdr(ctx, cursor)?;
            }
        }
        Sequence::Vector(vector) => {
            let word: Word = vector.into();
            for index in 0..ncl_object::simple_vector_length(ctx, word)? {
                result.push(ncl_object::simple_vector_ref(ctx, word, index)?);
            }
        }
        Sequence::String(string) => {
            let word: Word = string.into();
            for index in 0..ncl_object::string_length(ctx, word)? {
                let code = ncl_object::string_ref(ctx, word, index)?;
                result.push(Word::character(u32::from(code)));
            }
        }
        Sequence::BitVector(word) => result.extend(super::bit_values(ctx, word)?),
    }
    Ok(result)
}

fn keyword_name(ctx: &ThreadContext, word: Word) -> Result<String, ObjectError> {
    let ObjectRef::Symbol(symbol) = ncl_object::classify_object(ctx, word) else {
        return Err(ObjectError::TypeError);
    };
    let name = ncl_object::symbol_name(ctx, symbol)?;
    (0..ncl_object::string_length(ctx, name)?)
        .map(|index| ncl_object::string_ref(ctx, name, index))
        .collect()
}

fn parse_options(
    ctx: &ThreadContext,
    args: &[Word],
    required: usize,
) -> Result<(Vec<Word>, Options), ObjectError> {
    let mut positional = Vec::new();
    let mut options = Options::default();
    let mut index = 0;
    while index < args.len() {
        if args[index] != Word::NIL {
            let name = keyword_name(ctx, args[index]).ok();
            if name
                .as_deref()
                .is_some_and(|name| name == "START" || name == "END")
            {
                let value = *args.get(index + 1).ok_or(ObjectError::TypeError)?;
                let number = usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                    .map_err(|_| ObjectError::TypeError)?;
                if name.as_deref() == Some("START") {
                    options.start = number;
                } else {
                    options.end = Some(number);
                }
                index += 2;
                continue;
            }
        }
        positional.push(args[index]);
        index += 1;
    }
    if positional.len() < required {
        return Err(ObjectError::TypeError);
    }
    Ok((positional, options))
}

/// CLHS 3.4.1.4: an unknown keyword is an error unless the leftmost
/// `:ALLOW-OTHER-KEYS` is true.
fn check_fill_keywords(ctx: &mut ThreadContext, options: &[Word]) -> Result<(), ObjectError> {
    let mut allow_other_keys = None;
    let mut unknown = false;
    for &[key, value] in options.as_chunks::<2>().0 {
        match keyword_name(ctx, key).ok().as_deref() {
            Some("START" | "END") => {}
            Some("ALLOW-OTHER-KEYS") => {
                allow_other_keys.get_or_insert(value != Word::NIL);
            }
            Some(_) | None => unknown = true,
        }
    }
    if unknown && allow_other_keys != Some(true) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    Ok(())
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

fn set_value(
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
        Sequence::BitVector(word) => ncl_arrays::array_row_major_set(ctx, word, index, value)?,
    }
    Ok(())
}

fn fill_callback(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<Word, ObjectError> {
    let (positional, options) = parse_options(ctx, args.as_slice(), 2)?;
    check_fill_keywords(ctx, args.as_slice().get(2..).ok_or(ObjectError::TypeError)?)?;
    let sequence = sequence(ctx, positional[0])?;
    let length = values(ctx, sequence)?.len();
    let (start, end) = bounds(options, length)?;
    for index in start..end {
        set_value(ctx, sequence, index, positional[1])?;
    }
    Ok(positional[0])
}

fn replace_callback(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<Word, ObjectError> {
    let [destination_word, source_word, options @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let (mut start1, mut end1, mut start2, mut end2) = (None, None, None, None);
    for pair in options.chunks(2) {
        let [key, value] = pair else {
            return Err(ObjectError::TypeError);
        };
        let name = keyword_name(ctx, *key)?;
        let value = *value;
        let Some((_, target)) = [
            ("START1", &mut start1),
            ("END1", &mut end1),
            ("START2", &mut start2),
            ("END2", &mut end2),
        ]
        .into_iter()
        .find(|(key, _)| *key == name) else {
            continue;
        };
        if target.is_some() {
            continue;
        }
        let number = if name.starts_with("END") && value == Word::NIL {
            None
        } else {
            Some(
                usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                    .map_err(|_| ObjectError::TypeError)?,
            )
        };
        *target = Some(number);
    }
    let destination_options = Options {
        start: start1.flatten().unwrap_or(0),
        end: end1.flatten(),
    };
    let source_options = Options {
        start: start2.flatten().unwrap_or(0),
        end: end2.flatten(),
    };
    let destination = sequence(ctx, *destination_word)?;
    let source = sequence(ctx, *source_word).and_then(|source| values(ctx, source))?;
    let length = values(ctx, destination)?.len();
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

fn entry_callback(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    replace: bool,
) -> Result<Word, ObjectError> {
    let result = if replace {
        replace_callback(ctx, args)
    } else {
        fill_callback(ctx, args)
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
            lambda_list: LambdaList::new(
                &[SEQ, SEQ],
                &[],
                Some(parameter("options", ParameterType::Any)),
                REPLACE_KEYS,
                true,
            ),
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
