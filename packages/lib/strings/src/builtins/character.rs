/// Return the Unicode `General_Category` abbreviation for a scalar value.
#[must_use]
pub fn general_category(codepoint: u32) -> Option<&'static str> {
    if codepoint > 0x10_FFFF || (0xD800..=0xDFFF).contains(&codepoint) {
        return None;
    }
    unicode_data::GENERAL_CATEGORY_RANGES
        .iter()
        .find_map(|ranges| {
            ranges
                .binary_search_by(|(start, end, _)| {
                    if codepoint < *start {
                        std::cmp::Ordering::Greater
                    } else if codepoint > *end {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .ok()
                .map(|index| ranges[index].2)
        })
}

/// Return whether a word is a Lisp character.
#[must_use]
pub const fn characterp(value: Word) -> Word {
    if value.is_character() {
        Word::TRUE
    } else {
        Word::NIL
    }
}

const fn type_error(ctx: &mut ThreadContext, datum: Word, expected: ObjectType) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    ObjectError::TypeError
}

const fn program_error(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}

fn character(ctx: &mut ThreadContext, value: Word) -> Result<char, ObjectError> {
    value
        .as_character()
        .and_then(char::from_u32)
        .ok_or_else(|| type_error(ctx, value, ObjectType::Character))
}

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

/// Simple case mapping: a character has a counterpart only when the pair round-trips.
fn char_upcase(value: char) -> char {
    single(value.to_uppercase())
        .filter(|upper| upper.to_lowercase().eq([value]))
        .unwrap_or(value)
}

fn char_downcase(value: char) -> char {
    single(value.to_lowercase())
        .filter(|lower| lower.to_uppercase().eq([value]))
        .unwrap_or(value)
}

fn is_upper(value: char) -> bool {
    char_downcase(value) != value
}

fn is_lower(value: char) -> bool {
    char_upcase(value) != value
}

/// The value of a Unicode decimal digit (general category `Nd`).
fn decimal_digit(value: char) -> Option<u32> {
    let code = u32::from(value);
    let is_decimal = |code| general_category(code) == Some("Nd");
    if !is_decimal(code) {
        return None;
    }
    // `Nd` characters come in contiguous runs of ten that start at zero.
    let preceding = (1..=code)
        .take_while(|back| is_decimal(code - back))
        .count();
    u32::try_from(preceding % 10).ok()
}

fn is_alphanumeric(value: char) -> bool {
    value.is_alphabetic() || decimal_digit(value).is_some()
}

const fn boolean(value: bool) -> Word {
    if value { Word::TRUE } else { Word::NIL }
}

fn typed_character(value: Word) -> Result<Character, LispError> {
    Character::try_from_word(value).map_err(LispError::from)
}

fn char_code_typed(value: Character) -> Word {
    Word::fixnum(i64::from(value.value()))
}

fn char_code_typed_entry(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = typed_character(args.required(0)?).map_err(|error| {
        ctx.set_pending_lisp_error(error);
        ObjectError::TypeError
    })?;
    let result = char_code_typed(value);
    values.clear();
    Ok(result)
}

fn characterp_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(characterp(args.required(0)?))
}

fn code_char_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let datum = args.required(0)?;
    let code = datum
        .as_fixnum()
        .and_then(|code| u32::try_from(code).ok())
        .filter(|code| *code <= u32::from(char::MAX))
        .ok_or_else(|| type_error(ctx, datum, ObjectType::Fixnum))?;
    Ok(char::from_u32(code).map_or(Word::NIL, |value| Word::character(u32::from(value))))
}

fn builtin_words(args: &BuiltinArgs<'_>) -> Vec<Word> {
    (0..args.len())
        .filter_map(|index| args.get(index))
        .collect()
}

#[derive(Clone, Copy)]
enum CharOrder {
    /// Every adjacent pair must satisfy the predicate.
    Chain,
    /// Every pair must satisfy the predicate.
    Pairwise,
}

fn char_compare(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    order: CharOrder,
    fold: bool,
    predicate: fn(char, char) -> bool,
) -> Result<Word, ObjectError> {
    let chars = builtin_words(args)
        .into_iter()
        .map(|word| {
            character(ctx, word).map(|value| if fold { char_downcase(value) } else { value })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(boolean(match order {
        CharOrder::Chain => chars
            .iter()
            .zip(chars.iter().skip(1))
            .all(|(&left, &right)| predicate(left, right)),
        CharOrder::Pairwise => chars.iter().enumerate().all(|(index, &left)| {
            chars
                .iter()
                .skip(index + 1)
                .all(|&right| predicate(left, right))
        }),
    }))
}

fn alpha_char_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(boolean(value.is_alphabetic()))
}
fn alphanumericp_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(boolean(is_alphanumeric(value)))
}
fn upper_case_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(boolean(is_upper(value)))
}
fn lower_case_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(boolean(is_lower(value)))
}
fn both_case_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(boolean(is_upper(value) || is_lower(value)))
}
fn digit_char_p_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let c = character(ctx, args.required(0)?)?;
    let datum = args.get(1).unwrap_or_else(|| Word::fixnum(10));
    let radix = datum
        .as_fixnum()
        .filter(|radix| (2..=36).contains(radix))
        .ok_or_else(|| type_error(ctx, datum, ObjectType::Fixnum))?;
    let code = u32::from(c);
    let digit = if let Some(value) = decimal_digit(c) {
        i64::from(value)
    } else if c.is_ascii_uppercase() {
        i64::from(code - u32::from('A')) + 10
    } else if c.is_ascii_lowercase() {
        i64::from(code - u32::from('a')) + 10
    } else {
        return Ok(Word::NIL);
    };
    Ok(if digit < radix {
        Word::fixnum(digit)
    } else {
        Word::NIL
    })
}
fn char_upcase_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(Word::character(u32::from(char_upcase(value))))
}
fn char_downcase_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    Ok(Word::character(u32::from(char_downcase(value))))
}
fn char_int_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    char_code_typed_entry(ctx, runtime, args, values)
}
fn general_category_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = character(ctx, args.required(0)?)?;
    let category = general_category(u32::from(value)).ok_or(ObjectError::TypeError)?;
    ncl_object::make_string(ctx, runtime, &category.chars().collect::<Vec<_>>())
}
