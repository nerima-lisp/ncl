fn string_compare_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
    comparison: StringComparison,
    fold: bool,
) -> Result<Word, ObjectError> {
    let (left, right, left_start) = string_compare_values(ctx, args, fold)?;
    let ordering = left.as_slice().cmp(right.as_slice());
    let index = left
        .iter()
        .zip(&right)
        .take_while(|(left, right)| left == right)
        .count();
    let result = match comparison {
        StringComparison::Equal => ordering == std::cmp::Ordering::Equal,
        StringComparison::NotEqual => ordering != std::cmp::Ordering::Equal,
        StringComparison::Less => ordering == std::cmp::Ordering::Less,
        StringComparison::Greater => ordering == std::cmp::Ordering::Greater,
        StringComparison::NotGreater => ordering != std::cmp::Ordering::Greater,
        StringComparison::NotLess => ordering != std::cmp::Ordering::Less,
    };
    if !result {
        return Ok(Word::NIL);
    }
    if matches!(comparison, StringComparison::Equal) {
        Ok(Word::TRUE)
    } else {
        Ok(Word::fixnum(
            i64::try_from(left_start + index).map_err(|_| ObjectError::TypeError)?,
        ))
    }
}

#[derive(Clone, Copy)]
enum StringComparison {
    Equal,
    NotEqual,
    Less,
    Greater,
    NotGreater,
    NotLess,
}

fn string_compare_values(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    fold: bool,
) -> Result<(Vec<char>, Vec<char>, usize), ObjectError> {
    let mut left = string_chars(ctx, args.required(0)?)?;
    let mut right = string_chars(ctx, args.required(1)?)?;
    let [start1, end1, start2, end2] =
        keyword_values(ctx, args, 2, ["START1", "END1", "START2", "END2"])?;
    let (left_start, left_end) = bounds(ctx, start1, end1, left.len())?;
    let (right_start, right_end) = bounds(ctx, start2, end2, right.len())?;
    left.truncate(left_end);
    left.drain(..left_start);
    right.truncate(right_end);
    right.drain(..right_start);
    if fold {
        for value in left.iter_mut().chain(&mut right) {
            *value = char_downcase(*value);
        }
    }
    Ok((left, right, left_start))
}

fn string_equal_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Equal, false)
}
fn string_not_equal_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(
        ctx,
        runtime,
        args,
        values,
        StringComparison::NotEqual,
        false,
    )
}
fn string_less_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Less, false)
}
fn string_greater_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Greater, false)
}
fn string_not_greater_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(
        ctx,
        runtime,
        args,
        values,
        StringComparison::NotGreater,
        false,
    )
}
fn string_not_less_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::NotLess, false)
}
fn string_equal_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Equal, true)
}
fn string_not_equal_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::NotEqual, true)
}
fn string_less_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Less, true)
}
fn string_greater_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::Greater, true)
}
fn string_not_greater_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(
        ctx,
        runtime,
        args,
        values,
        StringComparison::NotGreater,
        true,
    )
}
fn string_not_less_ci_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_compare_builtin(ctx, runtime, args, values, StringComparison::NotLess, true)
}

fn string_case_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    mapping: CaseMapping,
) -> Result<Word, ObjectError> {
    let mut chars = string_chars(ctx, args.required(0)?)?;
    let [start, end] = keyword_values(ctx, args, 1, ["START", "END"])?;
    let (start, end) = bounds(ctx, start, end, chars.len())?;
    map_case(chars.iter_mut().take(end).skip(start), mapping);
    make_result_string(ctx, runtime, chars)
}

fn string_upcase_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_case_builtin(ctx, runtime, args, CaseMapping::Upcase)
}
fn string_downcase_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_case_builtin(ctx, runtime, args, CaseMapping::Downcase)
}
fn string_capitalize_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_case_builtin(ctx, runtime, args, CaseMapping::Capitalize)
}

fn make_string_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let size = index_value(ctx, args.required(0)?)?;
    let [initial, element_type] =
        keyword_values(ctx, args, 1, ["INITIAL-ELEMENT", "ELEMENT-TYPE"])?;
    if let Some(specifier) = element_type {
        check_character_type(ctx, runtime, specifier)?;
    }
    let initial = initial.map_or(Ok(' '), |value| character(ctx, value))?;
    make_result_string(ctx, runtime, std::iter::repeat_n(initial, size))
}

/// Accept the type specifiers that name a subtype of `character`.
fn check_character_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<(), ObjectError> {
    if specifier == Word::NIL {
        return Ok(());
    }
    if matches!(
        ncl_object::classify_object(ctx, specifier),
        ncl_object::ObjectRef::Symbol(_)
    ) && runtime.find_package(ctx, "COMMON-LISP")
        == Some(ncl_object::symbol_package(ctx, specifier)?)
    {
        let name = ncl_object::symbol_name(ctx, specifier)?;
        let name: String = read_string(ctx, name)?.into_iter().collect();
        if matches!(
            name.as_str(),
            "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR"
        ) {
            return Ok(());
        }
    }
    Err(type_error(ctx, specifier, ObjectType::Character))
}

/// Read a `char-bag`, which is any sequence of characters.
fn char_bag(ctx: &mut ThreadContext, bag: Word) -> Result<Vec<char>, ObjectError> {
    let words = match ncl_object::classify_object(ctx, bag) {
        ncl_object::ObjectRef::String(_) => return read_string(ctx, bag),
        ncl_object::ObjectRef::SimpleVector(_) => (0..simple_vector_length(ctx, bag)?)
            .map(|index| simple_vector_ref(ctx, bag, index))
            .collect::<Result<Vec<_>, _>>()?,
        ncl_object::ObjectRef::Cons(_) => {
            let mut words = Vec::new();
            let mut tail = bag;
            while matches!(
                ncl_object::classify_object(ctx, tail),
                ncl_object::ObjectRef::Cons(_)
            ) {
                words.push(ncl_object::car(ctx, tail)?);
                tail = ncl_object::cdr(ctx, tail)?;
            }
            if tail != Word::NIL {
                return Err(type_error(ctx, tail, ObjectType::Cons));
            }
            words
        }
        _ if bag == Word::NIL => Vec::new(),
        // check-added-lines: allow(wildcard) every other object is not a sequence.
        _ => return Err(type_error(ctx, bag, ObjectType::Cons)),
    };
    words.into_iter().map(|word| character(ctx, word)).collect()
}

fn trim_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    side: u8,
) -> Result<Word, ObjectError> {
    let bag = char_bag(ctx, args.required(0)?)?;
    let input = string_chars(ctx, args.required(1)?)?;
    let mut start = 0;
    let mut end = input.len();
    if side & 1 != 0 {
        while start < end && bag.contains(&input[start]) {
            start += 1;
        }
    }
    if side & 2 != 0 {
        while end > start && bag.contains(&input[end - 1]) {
            end -= 1;
        }
    }
    let trimmed = input.get(start..end).ok_or(ObjectError::TypeError)?;
    make_result_string(ctx, runtime, trimmed.iter().copied())
}
fn string_trim_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    trim_builtin(ctx, runtime, args, 3)
}
fn string_left_trim_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    trim_builtin(ctx, runtime, args, 1)
}
fn string_right_trim_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    trim_builtin(ctx, runtime, args, 2)
}
