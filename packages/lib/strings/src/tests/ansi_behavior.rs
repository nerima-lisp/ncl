use super::{call, call_result, keyword, string_value};
use ncl_object::{LispError, ObjectError, ObjectType, ProgramError, Runtime, ThreadContext, Word};

thread_local! {
    static SIGNALLED: std::cell::Cell<Option<LispError>> = const { std::cell::Cell::new(None) };
}

/// Stand in for the condition layer and keep the typed error the builtin raised.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature is fixed by LispErrorConverter"
)]
fn record(_: &mut ThreadContext, _: &Runtime, error: LispError) -> Result<Word, ObjectError> {
    SIGNALLED.set(Some(error));
    Ok(Word::NIL)
}

fn fresh() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    crate::register(&runtime).unwrap_or_else(|error| panic!("register: {error:?}"));
    runtime.register_lisp_error_converter(record);
    (runtime, ctx)
}

fn chars(values: &[char]) -> Vec<Word> {
    values
        .iter()
        .map(|&value| Word::character(u32::from(value)))
        .collect()
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, value: &str) -> Word {
    ncl_object::make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
        .unwrap_or_else(|error| panic!("string: {error:?}"))
}

fn failure(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> LispError {
    assert_eq!(
        call_result(runtime, ctx, name, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    SIGNALLED
        .take()
        .unwrap_or_else(|| panic!("{name} signalled no Lisp error"))
}

#[test]
fn character_comparisons_accept_one_argument_and_check_every_pair() {
    let (runtime, mut ctx) = fresh();
    for name in [
        "CHAR=",
        "CHAR/=",
        "CHAR<",
        "CHAR>",
        "CHAR<=",
        "CHAR>=",
        "CHAR-EQUAL",
        "CHAR-NOT-EQUAL",
        "CHAR-LESSP",
        "CHAR-GREATERP",
        "CHAR-NOT-GREATERP",
        "CHAR-NOT-LESSP",
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &chars(&['a'])),
            Word::TRUE,
            "{name}"
        );
    }
    for (name, args, expected) in [
        ("CHAR/=", ['a', 'b', 'a'], Word::NIL),
        ("CHAR/=", ['a', 'b', 'c'], Word::TRUE),
        ("CHAR-NOT-EQUAL", ['a', 'b', 'A'], Word::NIL),
    ] {
        assert_eq!(call(&runtime, &mut ctx, name, &chars(&args)), expected);
    }
    let mut args = chars(&['b', 'a']);
    args.push(Word::fixnum(1));
    assert_eq!(
        failure(&runtime, &mut ctx, "CHAR<", &args),
        LispError::TypeError {
            datum: Word::fixnum(1),
            expected: ObjectType::Character
        }
    );
}

#[test]
fn case_is_a_round_trip_pair() {
    let (runtime, mut ctx) = fresh();
    let sharp_s = Word::character(u32::from('ß'));
    assert_eq!(call(&runtime, &mut ctx, "CHAR-UPCASE", &[sharp_s]), sharp_s);
    assert_eq!(
        call(&runtime, &mut ctx, "BOTH-CASE-P", &[sharp_s]),
        Word::NIL
    );
    let input = string(&runtime, &mut ctx, "aß1b");
    let upper = call(&runtime, &mut ctx, "STRING-UPCASE", &[input]);
    assert_eq!(string_value(&ctx, upper), "Aß1B");
    assert_eq!(
        call(&runtime, &mut ctx, "ALPHANUMERICP", &chars(&['²'])),
        Word::NIL
    );
}

#[test]
fn code_char_returns_nil_for_surrogates_and_rejects_other_objects() {
    let (runtime, mut ctx) = fresh();
    assert_eq!(
        call(&runtime, &mut ctx, "CODE-CHAR", &[Word::fixnum(0xD800)]),
        Word::NIL
    );
    assert_eq!(
        failure(&runtime, &mut ctx, "CODE-CHAR", &[Word::fixnum(-1)]),
        LispError::TypeError {
            datum: Word::fixnum(-1),
            expected: ObjectType::Fixnum
        }
    );
}

#[test]
fn bounding_keywords_accept_nil_end_and_keep_the_leftmost_value() {
    let (runtime, mut ctx) = fresh();
    let input = string(&runtime, &mut ctx, "abc");
    let start = keyword(&mut ctx, &runtime, "START");
    let end = keyword(&mut ctx, &runtime, "END");
    let allow = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS");
    let other = keyword(&mut ctx, &runtime, "OTHER");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, end, Word::NIL],
    );
    assert_eq!(string_value(&ctx, upper), "ABC");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, start, Word::fixnum(1), start, Word::fixnum(2)],
    );
    assert_eq!(string_value(&ctx, upper), "aBC");
    let upper = call(
        &runtime,
        &mut ctx,
        "STRING-UPCASE",
        &[input, allow, Word::TRUE],
    );
    assert_eq!(string_value(&ctx, upper), "ABC");
    assert_eq!(
        failure(
            &runtime,
            &mut ctx,
            "STRING-UPCASE",
            &[input, other, Word::TRUE]
        ),
        LispError::ProgramError(ProgramError::UnknownKeyword)
    );
    assert_eq!(
        failure(&runtime, &mut ctx, "STRING-UPCASE", &[input, start]),
        LispError::ProgramError(ProgramError::OddKeywordArguments)
    );
    // The mismatch index of an equal prefix is the end of the first string.
    let same = string(&runtime, &mut ctx, "abc");
    assert_eq!(
        call(&runtime, &mut ctx, "STRING<=", &[input, same]),
        Word::fixnum(3)
    );
}

#[test]
fn trim_accepts_any_character_sequence_and_make_string_takes_an_element_type() {
    let (runtime, mut ctx) = fresh();
    let input = string(&runtime, &mut ctx, "xxaxx");
    let mut bag = ncl_object::make_cons(
        &mut ctx,
        &runtime,
        Word::character(u32::from('x')),
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("cons: {error:?}"));
    let _root = ncl_object::push_root(&mut ctx, &mut bag);
    let trimmed = call(&runtime, &mut ctx, "STRING-TRIM", &[bag, input]);
    assert_eq!(string_value(&ctx, trimmed), "a");
    let element_type = keyword(&mut ctx, &runtime, "ELEMENT-TYPE");
    let made = call(
        &runtime,
        &mut ctx,
        "MAKE-STRING",
        &[Word::fixnum(2), element_type, Word::NIL],
    );
    assert_eq!(string_value(&ctx, made), "  ");
}
