#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! Printer variables that readable output overrides, strings of every
//! representation, and the conditions that malformed arguments signal.

use std::cell::Cell;

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, FunctionObject, LispError, ObjectError, ObjectType, Package, ProgramError,
    Runtime, ThreadContext, Word, car, cdr, make_cons, make_simple_vector, make_string,
    make_structure, make_symbol, set_symbol_value, symbol_name,
};
use ncl_printer::{PrintCase, PrintError, PrintOptions, StringSink, write};

thread_local! {
    static RECORDED: Cell<Option<LispError>> = const { Cell::new(None) };
}

/// Keep the error a builtin signals, which `call_builtin` does not return.
fn record(_: &mut ThreadContext, _: &Runtime, error: LispError) -> Result<Word, ObjectError> {
    RECORDED.set(Some(error));
    Err(ObjectError::Unsupported)
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    runtime.register_lisp_error_converter(record);
    (runtime, ctx)
}

fn render(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: Word,
    options: &PrintOptions,
) -> Result<String, PrintError> {
    let mut sink = StringSink::new();
    write(ctx, runtime, object, &mut sink, options)?;
    Ok(sink.into_string())
}

fn intern(runtime: &Runtime, ctx: &mut ThreadContext, package: &str, name: &str) -> Word {
    let package = runtime.ensure_package(ctx, package).unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>()).unwrap()
}

fn contents(ctx: &ThreadContext, string: Word) -> String {
    (0..ncl_object::string_length(ctx, string).unwrap())
        .map(|index| ncl_object::string_ref(ctx, string, index).unwrap())
        .collect()
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name): (&str, &str),
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, package, name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function).unwrap(), args)
}

const fn vector_options(element_type: ArrayElementType, initial_element: Word) -> ArrayOptions {
    ArrayOptions {
        element_type,
        initial_element,
        adjustable: true,
        fill_pointer: Some(2),
        displaced_to: None,
        displaced_index_offset: 0,
    }
}

#[test]
fn readable_output_ignores_the_variables_that_abbreviate() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new()
        .with_readably(true)
        .with_array(false)
        .with_escape(false)
        .with_gensym(false)
        .with_length(Some(1))
        .with_level(Some(0));
    let text = string(&runtime, &mut ctx, "a");
    let name = string(&runtime, &mut ctx, "G");
    let gensym = make_symbol(&mut ctx, &runtime, name).unwrap();
    let vector = make_simple_vector(&mut ctx, &runtime, &[text, gensym, Word::fixnum(3)]).unwrap();
    assert_eq!(
        render(&runtime, &mut ctx, vector, &options).unwrap(),
        "#(\"a\" #:G 3)"
    );
}

#[test]
fn readable_output_rejects_an_array_whose_dimensions_are_lost() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let array = ArrayOptions {
        fill_pointer: None,
        ..vector_options(ArrayElementType::T, Word::NIL)
    };
    for (dimensions, text, readable) in [
        (vec![0, 1], "#2A()", false),
        (vec![2, 0, 3], "#3A(() ())", false),
        (vec![0, 0], "#2A()", true),
        (vec![2, 0], "#2A(() ())", true),
    ] {
        let array = make_array(&mut ctx, &runtime, &dimensions, array).unwrap();
        assert_eq!(render(&runtime, &mut ctx, array, &options).unwrap(), text);
        let expected = if readable {
            Ok(text.to_owned())
        } else {
            Err(PrintError::NotReadable(array))
        };
        assert_eq!(
            render(&runtime, &mut ctx, array, &options.with_readably(true)),
            expected
        );
    }
}

#[test]
fn a_vector_prints_up_to_its_fill_pointer() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let vector = vector_options(ArrayElementType::T, Word::fixnum(7));
    let vector = make_array(&mut ctx, &runtime, &[4], vector).unwrap();
    assert_eq!(
        render(&runtime, &mut ctx, vector, &options).unwrap(),
        "#(7 7)"
    );
}

#[test]
fn a_string_with_a_fill_pointer_prints_as_a_string() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_array(false).with_level(Some(0));
    let quote = Word::character(u32::from('"'));
    for element_type in [ArrayElementType::Character, ArrayElementType::BaseChar] {
        let text = make_array(
            &mut ctx,
            &runtime,
            &[5],
            vector_options(element_type, quote),
        )
        .unwrap();
        assert_eq!(
            render(&runtime, &mut ctx, text, &options).unwrap(),
            "\"\\\"\\\"\""
        );
        assert_eq!(
            render(&runtime, &mut ctx, text, &options.with_escape(false)).unwrap(),
            "\"\""
        );
    }
}

#[test]
fn a_structure_prints_as_many_slots_as_the_print_length() {
    let (runtime, mut ctx) = context();
    let name = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "POINT");
    let mut descriptors = Vec::new();
    for slot in ["X", "Y"] {
        let slot = intern(&runtime, &mut ctx, "COMMON-LISP-USER", slot);
        descriptors.push(make_simple_vector(&mut ctx, &runtime, &[slot]).unwrap());
    }
    let slots = make_simple_vector(&mut ctx, &runtime, &descriptors).unwrap();
    let class = [name, Word::NIL, Word::NIL, Word::NIL, slots];
    let class = make_simple_vector(&mut ctx, &runtime, &class).unwrap();
    let layout = runtime.register_structure_layout(2).unwrap();
    runtime
        .register_structure_class_with_parent(&mut ctx, layout, None, name, class)
        .unwrap();
    let point = [Word::fixnum(1), Word::fixnum(2)];
    let point = make_structure(&mut ctx, &runtime, layout, &point).unwrap();
    for (length, expected) in [
        (Some(0), "#S(POINT ...)"),
        (Some(1), "#S(POINT :X 1 ...)"),
        (Some(2), "#S(POINT :X 1 :Y 2)"),
        (None, "#S(POINT :X 1 :Y 2)"),
    ] {
        let options = PrintOptions::new().with_length(length);
        assert_eq!(
            render(&runtime, &mut ctx, point, &options).unwrap(),
            expected
        );
    }
}

#[test]
fn nil_and_t_follow_the_print_case() {
    let (runtime, mut ctx) = context();
    let list = make_simple_vector(&mut ctx, &runtime, &[Word::NIL, Word::TRUE]).unwrap();
    for (case, expected) in [
        (PrintCase::Upcase, "#(NIL T)"),
        (PrintCase::Downcase, "#(nil t)"),
        (PrintCase::Capitalize, "#(Nil T)"),
    ] {
        let options = PrintOptions::new().with_case(case);
        assert_eq!(
            render(&runtime, &mut ctx, list, &options).unwrap(),
            expected
        );
    }
}

#[test]
fn princ_binds_the_escape_and_readably_variables_to_false() {
    let (runtime, mut ctx) = context();
    let readably = intern(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-READABLY*");
    set_symbol_value(&mut ctx, readably, Word::TRUE).unwrap();
    let stream = call(
        &runtime,
        &mut ctx,
        ("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM"),
        &[],
    )
    .unwrap();
    let object = Word::character(u32::from('x'));
    call(
        &runtime,
        &mut ctx,
        ("COMMON-LISP", "PRINC"),
        &[object, stream],
    )
    .unwrap();
    let text = call(
        &runtime,
        &mut ctx,
        ("COMMON-LISP", "GET-OUTPUT-STREAM-STRING"),
        &[stream],
    )
    .unwrap();
    assert_eq!(contents(&ctx, text), "x");
    assert_eq!(
        ncl_object::symbol_value(&ctx, readably).unwrap(),
        Word::TRUE
    );
}

#[test]
fn malformed_keyword_arguments_are_program_errors() {
    let (runtime, mut ctx) = context();
    let escape = intern(&runtime, &mut ctx, "KEYWORD", "ESCAPE");
    let unknown = intern(&runtime, &mut ctx, "KEYWORD", "FOO");
    let object = Word::fixnum(1);
    let writer = ("COMMON-LISP", "WRITE-TO-STRING");
    for (args, error) in [
        (vec![object, escape], ProgramError::OddKeywordArguments),
        (
            vec![object, unknown, Word::NIL],
            ProgramError::UnknownKeyword,
        ),
        (
            vec![object, Word::fixnum(2), Word::NIL],
            ProgramError::UnknownKeyword,
        ),
    ] {
        assert!(call(&runtime, &mut ctx, writer, &args).is_err());
        assert_eq!(RECORDED.take(), Some(LispError::ProgramError(error)));
    }
}

fn type_error(ctx: &ThreadContext) -> (Word, Vec<String>) {
    let Some(LispError::Condition(ConditionErrorData::TypeError {
        datum,
        expected_type,
    })) = RECORDED.take()
    else {
        return (Word::NIL, Vec::new());
    };
    let mut names = Vec::new();
    let mut cursor = expected_type;
    while cursor.is_cons() {
        let name = symbol_name(ctx, car(ctx, cursor).unwrap()).unwrap();
        names.push(contents(ctx, name));
        cursor = cdr(ctx, cursor).unwrap();
    }
    (datum, names)
}

#[test]
fn a_wrong_newline_kind_or_table_names_the_expected_type() {
    let (runtime, mut ctx) = context();
    let symbol = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "LINEAR");
    let improper = make_cons(&mut ctx, &runtime, symbol, Word::NIL).unwrap();
    let newline = ("COMMON-LISP", "PPRINT-NEWLINE");
    let copy = ("COMMON-LISP", "COPY-PPRINT-DISPATCH");
    let kinds = ["MEMBER", "LINEAR", "MISER", "FILL", "MANDATORY"].as_slice();
    let table = ["CONS", "CONS", "LIST"].as_slice();
    for (function, datum, expected) in [
        (newline, symbol, kinds),
        (newline, Word::fixnum(3), kinds),
        (copy, symbol, table),
        (copy, improper, table),
    ] {
        assert!(call(&runtime, &mut ctx, function, &[datum]).is_err());
        let (reported, names) = type_error(&ctx);
        assert_eq!(reported, datum);
        assert_eq!(names, expected);
    }
}

#[test]
fn a_block_prefix_that_is_not_a_string_is_a_type_error() {
    let (runtime, mut ctx) = context();
    let block = ("NCL-EXT", "%PPRINT-LOGICAL-BLOCK");
    let empty = string(&runtime, &mut ctx, "");
    let datum = Word::fixnum(5);
    for args in [
        [Word::NIL, Word::NIL, datum, Word::NIL, empty, Word::NIL],
        [Word::NIL, Word::NIL, empty, Word::NIL, datum, Word::NIL],
    ] {
        assert!(call(&runtime, &mut ctx, block, &args).is_err());
        assert_eq!(
            RECORDED.take(),
            Some(LispError::TypeError {
                datum,
                expected: ObjectType::String,
            })
        );
    }
}
