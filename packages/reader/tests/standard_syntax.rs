#![expect(clippy::unwrap_used, reason = "Tests assert on reader behavior.")]

//! Standard syntax cases taken from ansi-test's reader chapter.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word,
    car, cdr, simple_vector_length, simple_vector_ref, string_length, string_ref, symbol_name,
};
use ncl_reader::{ReadError, ReadOptions, ReadSuppression, ReadtableCase, read_from_string};

fn fresh() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

fn read(text: &str, runtime: &Runtime, ctx: &mut ThreadContext) -> Result<Word, ReadError> {
    let options = ReadOptions::standard(ctx, runtime).unwrap();
    read_from_string(ctx, runtime, text, &options).map(Option::unwrap)
}

fn name_of(ctx: &ThreadContext, symbol: Word) -> String {
    let name = symbol_name(ctx, symbol).unwrap();
    (0..string_length(ctx, name).unwrap())
        .map(|index| string_ref(ctx, name, index).unwrap())
        .collect()
}

#[test]
fn escape_syntax_and_missing_digits_make_symbols() {
    let (runtime, mut ctx) = fresh();
    for (text, name) in [
        ("123||", "123"),
        ("||123", "123"),
        ("1||2", "12"),
        (".f", ".F"),
        (".e1", ".E1"),
        ("+e1", "+E1"),
        ("1.e", "1.E"),
        ("..a", "..A"),
        ("|.|", "."),
    ] {
        let symbol = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
}

#[test]
fn dot_only_tokens_are_rejected_unless_suppressed() {
    let (runtime, mut ctx) = fresh();
    for text in [".", "..", "...", "(a ..)", "(a ... b)"] {
        assert!(
            matches!(
                read(text, &runtime, &mut ctx),
                Err(ReadError::InvalidSymbolToken(_))
            ),
            "{text}"
        );
        let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
        options.set_read_suppression(ReadSuppression::Discard);
        assert_eq!(
            read_from_string(&mut ctx, &runtime, text, &options),
            Ok(Some(Word::NIL)),
            "{text}"
        );
    }
}

#[test]
fn comments_may_follow_a_dotted_cdr() {
    let (runtime, mut ctx) = fresh();
    for text in [
        "(a . b #|x|#)",
        "(a . b #|x|# ; y\n )",
        "(a .(b))",
        "(a . #|x|# b)",
    ] {
        let form = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, car(&ctx, form).unwrap()), "A", "{text}");
    }
    let form = read("(a .\"s\")", &runtime, &mut ctx).unwrap();
    assert_eq!(string_length(&ctx, cdr(&ctx, form).unwrap()), Ok(1));
    assert_eq!(
        read("(a . b #|x|# c)", &runtime, &mut ctx),
        Err(ReadError::UnmatchedRightParen)
    );
    assert_eq!(
        read("(a . b #|x|#", &runtime, &mut ctx),
        Err(ReadError::UnexpectedEof)
    );
}

#[test]
fn sized_vectors_repeat_the_last_element() {
    let (runtime, mut ctx) = fresh();
    for (text, length) in [("#3(1 2)", 3), ("#2(1 2)", 2), ("#0()", 0), ("#()", 0)] {
        let vector = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(simple_vector_length(&ctx, vector), Ok(length), "{text}");
    }
    let vector = read("#3(1 2)", &runtime, &mut ctx).unwrap();
    assert_eq!(simple_vector_ref(&ctx, vector, 2), Ok(Word::fixnum(2)));
    for text in ["#5*101", "#3*101", "#0*", "#*"] {
        assert!(read(text, &runtime, &mut ctx).is_ok(), "{text}");
    }
}

#[test]
fn malformed_vectors_are_rejected_unless_suppressed() {
    let (runtime, mut ctx) = fresh();
    for text in [
        "#1(1 2)", "#2()", "#(1 . 2)", "#*012", "#2*101", "#2*", "#*\\1",
    ] {
        assert_eq!(
            read(text, &runtime, &mut ctx),
            Err(ReadError::ArraySyntax),
            "{text}"
        );
        let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
        options.set_read_suppression(ReadSuppression::Discard);
        assert_eq!(
            read_from_string(&mut ctx, &runtime, text, &options),
            Ok(Some(Word::NIL)),
            "{text}"
        );
    }
}

#[test]
fn invert_case_looks_at_the_whole_token() {
    let (runtime, mut ctx) = fresh();
    let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let table = options.readtable().object().as_word();
    ctx.write_object_slot(table, ncl_object::readtable_offset::CASE, Word::fixnum(3))
        .unwrap();
    assert_eq!(
        options.readtable().case_mode(&ctx),
        Ok(ReadtableCase::Invert)
    );
    for (text, name) in [
        ("abc", "ABC"),
        ("ABC", "abc"),
        ("aBc", "aBc"),
        ("ab|C|", "ABC"),
        ("12-", "12-"),
    ] {
        let symbol = read_from_string(&mut ctx, &runtime, text, &options)
            .unwrap()
            .unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
}

#[test]
fn read_from_string_accepts_non_simple_strings() {
    let (runtime, mut ctx) = fresh();
    ncl_reader::register(&runtime).unwrap();
    let characters = |ctx: &mut ThreadContext, options: &mut ArrayOptions<'_>, text: &str| {
        let contents = text
            .chars()
            .map(|c| Word::character(u32::from(c)))
            .collect::<Vec<_>>();
        options.initial_contents = Some(&contents);
        make_array(ctx, &runtime, options).unwrap()
    };
    let mut filled = ArrayOptions::new(&[5]);
    filled.element_type = ArrayElementType::Character;
    filled.fill_pointer = Some(3);
    let mut adjustable = ArrayOptions::new(&[3]);
    adjustable.element_type = ArrayElementType::BaseChar;
    adjustable.adjustable = true;
    let mut plain = ArrayOptions::new(&[3]);
    plain.element_type = ArrayElementType::Character;
    let mut bits = ArrayOptions::new(&[3]);
    bits.element_type = ArrayElementType::Bit;

    for (label, options, text) in [
        ("fill pointer", &mut filled, "12345"),
        ("adjustable", &mut adjustable, "123"),
        ("specialized", &mut plain, "123"),
    ] {
        let string = characters(&mut ctx, options, text);
        assert_eq!(
            call_read_from_string(&mut ctx, &runtime, string),
            Ok(Word::fixnum(123)),
            "{label}"
        );
    }
    bits.initial_element = Word::fixnum(0);
    let not_a_string = make_array(&mut ctx, &runtime, &bits).unwrap();
    assert_eq!(
        call_read_from_string(&mut ctx, &runtime, not_a_string),
        Err(ObjectError::TypeError)
    );
}

fn call_read_from_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    string: Word,
) -> Result<Word, ObjectError> {
    let string = HeapRootedWord::new(ctx, string)?;
    let function = runtime
        .function(ctx, "COMMON-LISP", "READ-FROM-STRING")
        .unwrap();
    runtime.call_builtin(
        ctx,
        FunctionObject::try_from(function).unwrap(),
        &[string.get()],
    )
}
