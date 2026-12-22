fn char_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let string = string_designator(ctx, args.required(0)?)?;
    let index = string_index(ctx, args)?;
    Ok(Word::character(
        u32::from(string_ref(ctx, string, index)?),
    ))
}

fn schar_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    char_builtin(ctx, runtime, args, values)
}

fn char_set_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let string = args.required(0)?;
    let index = string_index(ctx, args)?;
    let value = args.required(2)?;
    let element = character(ctx, value)?;
    string_set(ctx, string, index, element)?;
    Ok(value)
}

fn named_character(name: &str) -> Option<char> {
    match name {
        "NULL" | "NUL" => Some('\0'),
        "BELL" | "BEL" => Some('\u{7}'),
        "BACKSPACE" => Some('\u{8}'),
        "TAB" => Some('\t'),
        "LINEFEED" | "NEWLINE" => Some('\n'),
        "PAGE" => Some('\u{c}'),
        "RETURN" => Some('\r'),
        "ESCAPE" | "ESC" => Some('\u{1b}'),
        "SPACE" => Some(' '),
        "RUBOUT" | "DELETE" => Some('\u{7f}'),
        _ => None,
    }
}

fn char_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    let name = match value {
        '\0' => Some("Nul"),
        '\u{7}' => Some("Bel"),
        '\u{8}' => Some("Backspace"),
        '\t' => Some("Tab"),
        '\n' => Some("Newline"),
        '\u{c}' => Some("Page"),
        '\r' => Some("Return"),
        '\u{1b}' => Some("Esc"),
        ' ' => Some("Space"),
        '\u{7f}' => Some("Rubout"),
        _ => None,
    };
    name.map_or(Ok(Word::NIL), |name| {
        make_result_string(ctx, runtime, name.chars())
    })
}

fn name_char_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name: String = string_chars(ctx, args.required(0)?)?.into_iter().collect();
    let uppercase = name.to_ascii_uppercase();
    Ok(named_character(&uppercase).map_or(Word::NIL, |value| Word::character(value as u32)))
}

fn digit_char_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let digit = args
        .required(0)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)?;
    let radix = args.get(1).map_or(Ok(10), |value| {
        value.as_fixnum().ok_or(ObjectError::TypeError)
    })?;
    if !(2..=36).contains(&radix) {
        return Err(ObjectError::TypeError);
    }
    if !(0..radix).contains(&digit) {
        return Ok(Word::NIL);
    }
    let value = u8::try_from(digit).map_err(|_| ObjectError::TypeError)?;
    Ok(Word::character(if value < 10 {
        u32::from(b'0' + value)
    } else {
        u32::from(b'A' + value - 10)
    }))
}

fn graphic_char_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(if !value.is_control() && value != '\u{7f}' {
        Word::TRUE
    } else {
        Word::NIL
    })
}

fn standard_char_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(if value == '\n' || (' '..='~').contains(&value) {
        Word::TRUE
    } else {
        Word::NIL
    })
}

#[derive(Clone, Copy)]
enum CaseMapping {
    Upcase,
    Downcase,
    Capitalize,
}

fn map_case<'a>(chars: impl Iterator<Item = &'a mut char>, mapping: CaseMapping) {
    let mut word_start = true;
    for value in chars {
        let upper = match mapping {
            CaseMapping::Upcase => true,
            CaseMapping::Downcase => false,
            CaseMapping::Capitalize => word_start,
        };
        word_start = !is_alphanumeric(*value);
        *value = if upper {
            char_upcase(*value)
        } else {
            char_downcase(*value)
        };
    }
}

fn nstring_case_builtin(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    mapping: CaseMapping,
) -> Result<Word, ObjectError> {
    let string = args.required(0)?;
    if !matches!(
        ncl_object::classify_object(ctx, string),
        ncl_object::ObjectRef::String(_)
    ) {
        return Err(type_error(ctx, string, ObjectType::String));
    }
    let mut scope = ncl_object::Scope::new(ctx);
    let string_handle = scope.root::<Word>(ncl_object::Local::from_word(string));
    let [start, end] = keyword_values(scope.context_mut(), args, 1, ["START", "END"])?;
    let string = scope.get(string_handle).as_word();
    let mut chars = read_string(scope.context(), string)?;
    let (start, end) = bounds(scope.context_mut(), start, end, chars.len())?;
    map_case(chars.iter_mut().take(end).skip(start), mapping);
    for (index, &value) in chars.iter().enumerate().take(end).skip(start) {
        let string = scope.get(string_handle).as_word();
        string_set(scope.context_mut(), string, index, value)?;
    }
    Ok(scope.get(string_handle).as_word())
}

fn nstring_upcase_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    nstring_case_builtin(ctx, args, CaseMapping::Upcase)
}

fn nstring_downcase_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    nstring_case_builtin(ctx, args, CaseMapping::Downcase)
}

fn nstring_capitalize_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    nstring_case_builtin(ctx, args, CaseMapping::Capitalize)
}

fn simple_string_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if matches!(
            ncl_object::classify_object(ctx, args.required(0)?),
            ncl_object::ObjectRef::String(_)
        ) {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

fn make_result_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    chars: impl IntoIterator<Item = char>,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let result = scope.make_string(runtime, &chars.into_iter().collect::<Vec<_>>())?;
    Ok(scope.get(result).as_word())
}

fn stringp_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if matches!(
            ncl_object::classify_object(ctx, args.required(0)?),
            ncl_object::ObjectRef::String(_)
        ) {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

fn character_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    if value.is_character() {
        return Ok(value);
    }
    let chars = string_chars(ctx, value)?;
    if chars.len() == 1 {
        Ok(Word::character(chars[0] as u32))
    } else {
        Err(type_error(ctx, value, ObjectType::Character))
    }
}

fn string_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    match ncl_object::classify_object(ctx, value) {
        ncl_object::ObjectRef::String(_) | ncl_object::ObjectRef::Symbol(_) => {
            Ok(string_designator(ctx, value)?)
        }
        ncl_object::ObjectRef::Character(_) => {
            let value = character(ctx, value)?;
            make_result_string(ctx, runtime, [value])
        }
        // check-added-lines: allow(wildcard) every other object is not a string designator.
        _ => Err(type_error(ctx, value, ObjectType::String)),
    }
}
