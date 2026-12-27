#![expect(clippy::unwrap_used, reason = "Tests assert on reader behavior.")]

//! Standard syntax cases taken from ansi-test's reader chapter.

use ncl_arrays::{ArrayOptions, array_row_major_ref, array_row_major_set, make_array};
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext,
    Word, array_dimensions, car, cdr, set_symbol_value, simple_vector_length, simple_vector_ref,
    string_length, string_ref, symbol_name,
};
use ncl_reader::{
    ReadBase, ReadError, ReadOptions, ReadSuppression, ReadtableCase, read_from_string,
};

fn context(runtime: &Runtime) -> ThreadContext {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime).unwrap();
    ctx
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
fn trailing_empty_escape_and_dots_make_symbols() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    for (text, name) in [("123||", "123"), ("..a", "..A"), ("|.|", ".")] {
        let symbol = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
}

#[test]
fn an_empty_multiple_escape_anywhere_makes_dots_a_symbol() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    for (text, name) in [(".||.", ".."), ("||..", ".."), ("||.", ".")] {
        let symbol = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
    let list = read("(a ||. b)", &runtime, &mut ctx).unwrap();
    let rest = cdr(&ctx, list).unwrap();
    assert_eq!(name_of(&ctx, car(&ctx, rest).unwrap()), ".");
    let dot_cell = cdr(&ctx, rest).unwrap();
    assert_eq!(name_of(&ctx, car(&ctx, dot_cell).unwrap()), "B");
    assert_eq!(cdr(&ctx, dot_cell), Ok(Word::NIL));
}

#[test]
fn dotted_integers_are_decimal_in_any_read_base() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    options.set_read_base(ReadBase::new(36).unwrap());
    for (text, value) in [("10.", 10), ("-10.", -10), ("10", 36), ("e", 14)] {
        assert_eq!(
            read_from_string(&mut ctx, &runtime, text, &options),
            Ok(Some(Word::fixnum(value))),
            "{text}"
        );
    }
    for (text, name) in [("e.", "E."), ("c.", "C.")] {
        let symbol = read_from_string(&mut ctx, &runtime, text, &options)
            .unwrap()
            .unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
}

#[test]
fn dot_only_tokens_are_rejected_unless_suppressed() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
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
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    for text in [
        "(a . b #|x|#)",
        "(a . b #|x|# ; y\n )",
        "(a .(b))",
        "(a . #|x|# b)",
    ] {
        let form = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, car(&ctx, form).unwrap()), "A", "{text}");
        let mut tail = cdr(&ctx, form).unwrap();
        if tail.is_cons() {
            assert_eq!(cdr(&ctx, tail), Ok(Word::NIL), "{text}");
            tail = car(&ctx, tail).unwrap();
        }
        assert_eq!(name_of(&ctx, tail), "B", "{text}");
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
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    for (text, length) in [("#3(1 2)", 3), ("#2(1 2)", 2), ("#0()", 0), ("#()", 0)] {
        let vector = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(simple_vector_length(&ctx, vector), Ok(length), "{text}");
    }
    let vector = read("#3(1 2)", &runtime, &mut ctx).unwrap();
    assert_eq!(simple_vector_ref(&ctx, vector, 2), Ok(Word::fixnum(2)));
    for (text, bits) in [
        ("#5*101", &[1, 0, 1, 1, 1][..]),
        ("#3*101", &[1, 0, 1][..]),
        ("#0*", &[][..]),
        ("#*", &[][..]),
    ] {
        let vector = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(
            array_dimensions(&ctx, vector).unwrap(),
            [bits.len()],
            "{text}"
        );
        for (index, &bit) in bits.iter().enumerate() {
            assert_eq!(
                array_row_major_ref(&ctx, vector, index).unwrap(),
                Word::fixnum(bit),
                "{text} [{index}]"
            );
        }
    }
}

#[test]
fn malformed_vectors_are_rejected_unless_suppressed() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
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
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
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
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    ncl_reader::register(&runtime, &mut ctx).unwrap();
    let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
    let common_lisp = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let (package_variable, _) = Package::from_word(common_lisp)
        .intern(&mut ctx, &runtime, "*PACKAGE*")
        .unwrap();
    set_symbol_value(&mut ctx, package_variable, user).unwrap();
    for (element_type, adjustable, fill_pointer, text) in [
        (ArrayElementType::Character, false, Some(3), "12345"),
        (ArrayElementType::BaseChar, true, None, "123"),
        (ArrayElementType::Character, false, None, "123"),
    ] {
        let string = character_array(
            &mut ctx,
            &runtime,
            element_type,
            adjustable,
            fill_pointer,
            text,
        );
        assert_eq!(
            call_read_from_string(&mut ctx, &runtime, string),
            Ok(Word::fixnum(123)),
            "{element_type:?} {adjustable} {fill_pointer:?}"
        );
    }
    let bits = make_array(
        &mut ctx,
        &runtime,
        &[3],
        ArrayOptions {
            element_type: ArrayElementType::Bit,
            initial_element: Word::fixnum(0),
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    let matrix = make_array(
        &mut ctx,
        &runtime,
        &[1, 1],
        ArrayOptions {
            element_type: ArrayElementType::Character,
            initial_element: Word::character(u32::from('1')),
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    assert_eq!(
        call_read_from_string(&mut ctx, &runtime, matrix),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_read_from_string(&mut ctx, &runtime, bits),
        Err(ObjectError::TypeError)
    );
}

fn character_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    adjustable: bool,
    fill_pointer: Option<usize>,
    text: &str,
) -> Word {
    let array = make_array(
        ctx,
        runtime,
        &[text.len()],
        ArrayOptions {
            element_type,
            initial_element: Word::character(u32::from(' ')),
            adjustable,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    for (index, character) in text.chars().enumerate() {
        array_row_major_set(ctx, array, index, Word::character(u32::from(character))).unwrap();
    }
    array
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

#[test]
fn double_colon_markers_cover_packages_and_empty_names() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
    assert_eq!(read("COMMON-LISP-USER::", &runtime, &mut ctx), Ok(user));
    for (text, name) in [("COMMON-LISP-USER::||", ""), ("COMMON-LISP-USER::a", "A")] {
        let symbol = read(text, &runtime, &mut ctx).unwrap();
        assert_eq!(name_of(&ctx, symbol), name, "{text}");
    }
    for text in ["::a", "a:b:c", "a:::b"] {
        assert!(
            matches!(
                read(text, &runtime, &mut ctx),
                Err(ReadError::InvalidSymbolToken(_))
            ),
            "{text}"
        );
    }
}

#[test]
fn unterminated_lists_quotes_and_vectors_are_errors() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = context(&runtime);
    for text in [
        "'",
        "'\"",
        "'#|",
        "(#|",
        "(\"",
        "(a #|",
        "(a .",
        "(a . #|",
        "(a . \"",
        "(a . b",
        "(a . b #|",
        "(a . b \"",
        "#(1",
        "#*|1",
    ] {
        assert!(read(text, &runtime, &mut ctx).is_err(), "{text}");
    }
}
