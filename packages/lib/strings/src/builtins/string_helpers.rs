macro_rules! char_comparison {
    ($name:ident, $order:ident, $fold:literal, $predicate:expr) => {
        fn $name(
            ctx: &mut ThreadContext,
            _: &Runtime,
            args: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            char_compare(ctx, args, CharOrder::$order, $fold, $predicate)
        }
    };
}

char_comparison!(char_equal_builtin, Chain, false, |x, y| x == y);
char_comparison!(char_not_equal_builtin, Pairwise, false, |x, y| x != y);
char_comparison!(char_less_builtin, Chain, false, |x, y| x < y);
char_comparison!(char_greater_builtin, Chain, false, |x, y| x > y);
char_comparison!(char_not_greater_builtin, Chain, false, |x, y| x <= y);
char_comparison!(char_not_less_builtin, Chain, false, |x, y| x >= y);
char_comparison!(char_equal_ci_builtin, Chain, true, |x, y| x == y);
char_comparison!(char_not_equal_ci_builtin, Pairwise, true, |x, y| x != y);
char_comparison!(char_less_ci_builtin, Chain, true, |x, y| x < y);
char_comparison!(char_greater_ci_builtin, Chain, true, |x, y| x > y);
char_comparison!(char_not_greater_ci_builtin, Chain, true, |x, y| x <= y);
char_comparison!(char_not_less_ci_builtin, Chain, true, |x, y| x >= y);

fn string_designator(ctx: &mut ThreadContext, value: Word) -> Result<Word, ObjectError> {
    if is_string(ctx, value) {
        return Ok(value);
    }
    match ncl_object::classify_object(ctx, value) {
        ncl_object::ObjectRef::Symbol(_) => ncl_object::symbol_name(ctx, value),
        // check-added-lines: allow(wildcard) every other object is not a string designator.
        _ => Err(type_error(ctx, value, ObjectType::String)),
    }
}

fn read_string(ctx: &ThreadContext, string: Word) -> Result<Vec<char>, ObjectError> {
    (0..vector_length(ctx, string)?)
        .map(|index| element_character(ctx, string, index))
        .collect()
}

/// Read one character of a string, ignoring its fill pointer.
fn element_character(ctx: &ThreadContext, string: Word, index: usize) -> Result<char, ObjectError> {
    array_row_major_ref(ctx, string, index)?
        .as_character()
        .and_then(char::from_u32)
        .ok_or(ObjectError::TypeError)
}

fn set_element_character(
    ctx: &mut ThreadContext,
    string: Word,
    index: usize,
    value: char,
) -> Result<(), ObjectError> {
    array_row_major_set(ctx, string, index, Word::character(u32::from(value)))
}

fn string_chars(ctx: &mut ThreadContext, value: Word) -> Result<Vec<char>, ObjectError> {
    if value.is_character() {
        return Ok(vec![character(ctx, value)?]);
    }
    let string = string_designator(ctx, value)?;
    read_string(ctx, string)
}

fn index_value(ctx: &mut ThreadContext, datum: Word) -> Result<usize, ObjectError> {
    datum
        .as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| type_error(ctx, datum, ObjectType::Fixnum))
}

fn string_index(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<usize, ObjectError> {
    index_value(ctx, args.required(1)?)
}

fn keyword_name(ctx: &mut ThreadContext, runtime: &Runtime, value: Word) -> Result<Option<String>, ObjectError> {
    let ncl_object::ObjectRef::Symbol(symbol) = ncl_object::classify_object(ctx, value) else {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    };
    let keyword = runtime.find_package(ctx, "KEYWORD").ok_or(ObjectError::TypeError)?;
    if ncl_object::symbol_package(ctx, symbol)? != keyword {
        return Ok(None);
    }
    let name = ncl_object::symbol_name(ctx, symbol)?;
    Ok(Some(read_string(ctx, name)?.into_iter().collect()))
}

/// Collect the keyword arguments starting at `from`; the leftmost occurrence wins.
fn keyword_values<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    from: usize,
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    if !args.len().saturating_sub(from).is_multiple_of(2) {
        return Err(program_error(ctx, ProgramError::OddKeywordArguments));
    }
    let mut found = [None; N];
    let mut allow_other_keys = None;
    let mut unknown = false;
    for index in (from..args.len()).step_by(2) {
        let name = keyword_name(ctx, runtime, args.required(index)?)?;
        let value = args.required(index + 1)?;
        if let Some(slot) = names.iter().position(|candidate| Some(*candidate) == name.as_deref()) {
            if let Some(entry) = found.get_mut(slot) {
                entry.get_or_insert(value);
            }
        } else if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value);
        } else {
            unknown = true;
        }
    }
    if unknown && allow_other_keys.is_none_or(|value| value == Word::NIL) {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    }
    Ok(found)
}

/// Resolve a `:start`/`:end` pair against a sequence of `length` elements.
fn bounds(
    ctx: &mut ThreadContext,
    start: Option<Word>,
    end: Option<Word>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let last = match end {
        None | Some(Word::NIL) => length,
        Some(datum) => {
            let value = index_value(ctx, datum)?;
            if value > length {
                return Err(type_error(ctx, datum, ObjectType::Fixnum));
            }
            value
        }
    };
    let first = match start {
        None => 0,
        Some(datum) => {
            let value = index_value(ctx, datum)?;
            if value > last {
                return Err(type_error(ctx, datum, ObjectType::Fixnum));
            }
            value
        }
    };
    Ok((first, last))
}
