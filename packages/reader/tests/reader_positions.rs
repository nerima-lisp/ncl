#![expect(clippy::unwrap_used, reason = "Tests assert on reader results.")]

//! Tests for reader source positions and delimited lists.

use ncl_object::{Package, Runtime, ThreadContext, Word, car, cdr};
use ncl_packages::RuntimePackageOperations;
use ncl_reader::{
    CharSource, ReadError, ReadOptions, StringSource, read, read_delimited_list,
    read_preserving_whitespace,
};

#[test]
fn quoted_and_dotted_forms_propagate_reader_errors() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    for (input, expected) in [
        ("'", ReadError::UnexpectedEof),
        ("'#z", ReadError::UndefinedDispatchMacro('z')),
        ("(a . #z)", ReadError::UndefinedDispatchMacro('z')),
    ] {
        let mut source = StringSource::new(input);
        assert_eq!(
            read(&mut ctx, &runtime, &mut source, &options),
            Err(expected),
            "{input}"
        );
    }
}

#[test]
fn preserving_whitespace_leaves_the_delimiter_after_a_token() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let mut source = StringSource::new("; comment\n12 34");
    assert_eq!(
        read_preserving_whitespace(&mut ctx, &runtime, &mut source, &options).unwrap(),
        Some(Word::fixnum(12))
    );
    assert_eq!(source.peek_char(), Some(' '));
    assert_eq!(
        read(&mut ctx, &runtime, &mut source, &options).unwrap(),
        Some(Word::fixnum(34))
    );
}

#[test]
fn delimited_list_consumes_its_closing_parenthesis() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let mut source = StringSource::new("1 2)tail");
    let list = read_delimited_list(&mut ctx, &runtime, &mut source, &options).unwrap();
    assert_eq!(car(&ctx, list).unwrap(), Word::fixnum(1));
    let tail = cdr(&ctx, list).unwrap();
    assert_eq!(car(&ctx, tail).unwrap(), Word::fixnum(2));
    assert_eq!(cdr(&ctx, tail).unwrap(), Word::NIL);
    assert_eq!(source.peek_char(), Some('t'));
}

#[test]
fn delimited_list_rejects_a_nil_readtable_without_consuming_input() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    options
        .set_readtable(
            &ctx,
            ncl_reader::Readtable::from_object(ncl_readtables::Readtable::from_word(Word::NIL)),
        )
        .unwrap();
    let mut source = StringSource::new("1)");
    assert_eq!(
        read_delimited_list(&mut ctx, &runtime, &mut source, &options),
        Err(ReadError::Object(ncl_object::ObjectError::TypeError))
    );
    assert_eq!(source.peek_char(), Some('1'));
}

#[test]
fn registration_restores_the_standard_package() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    assert!(
        runtime
            .delete_package(&mut ctx, Package::from_word(package))
            .unwrap()
    );
    assert_eq!(runtime.find_package(&ctx, "COMMON-LISP"), None);
    ncl_reader::register(&runtime).unwrap();
    assert!(runtime.find_package(&ctx, "COMMON-LISP").is_some());
}

#[test]
fn read_from_string_reports_a_deleted_common_lisp_package() {
    use ncl_object::{FunctionObject, HeapRootedWord, ObjectError, make_string};

    for case in ["input", "type", "index"] {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_reader::register(&runtime).unwrap();
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .unwrap();
        let function = HeapRootedWord::new(&ctx, function).unwrap();
        let input = make_string(&mut ctx, &runtime, &['1']).unwrap();
        let input = HeapRootedWord::new(&ctx, input).unwrap();
        let keyword = runtime.find_package(&ctx, "KEYWORD").unwrap();
        let start = Package::from_word(keyword)
            .intern(&mut ctx, &runtime, "START")
            .unwrap()
            .0;
        let start = HeapRootedWord::new(&ctx, start).unwrap();
        let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        assert!(
            runtime
                .delete_package(&mut ctx, Package::from_word(package))
                .unwrap()
        );

        let arguments = if case == "input" {
            vec![input.get()]
        } else if case == "type" {
            vec![Word::fixnum(1)]
        } else {
            vec![
                input.get(),
                Word::NIL,
                Word::NIL,
                start.get(),
                Word::fixnum(-1),
            ]
        };
        assert_eq!(
            runtime.call_builtin(
                &mut ctx,
                FunctionObject::try_from(function.get()).unwrap(),
                &arguments
            ),
            Err(ObjectError::TypeError),
            "{case}"
        );
    }
}

#[test]
fn read_from_string_rejects_keyword_arguments_when_keyword_package_is_deleted() {
    use ncl_object::{FunctionObject, HeapRootedWord, ObjectError, make_string};

    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_reader::register(&runtime).unwrap();
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
        .unwrap();
    let function = HeapRootedWord::new(&ctx, function).unwrap();
    let input = make_string(&mut ctx, &runtime, &['1']).unwrap();
    let input = HeapRootedWord::new(&ctx, input).unwrap();
    let package = runtime.find_package(&ctx, "KEYWORD").unwrap();
    let start = Package::from_word(package)
        .intern(&mut ctx, &runtime, "START")
        .unwrap()
        .0;
    let start = HeapRootedWord::new(&ctx, start).unwrap();
    assert!(
        runtime
            .delete_package(&mut ctx, Package::from_word(package))
            .unwrap()
    );
    let arguments = [
        input.get(),
        Word::NIL,
        Word::NIL,
        start.get(),
        Word::fixnum(0),
    ];
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            FunctionObject::try_from(function.get()).unwrap(),
            &arguments
        ),
        Err(ObjectError::PackageConflict)
    );
}

#[test]
fn empty_current_package_is_rejected() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    assert!(matches!(
        options.set_current_package(""),
        Err(ncl_reader::ReadError::InvalidSymbolToken(name)) if name.is_empty()
    ));
}

#[test]
fn read_from_string_builtin_rejects_invalid_live_reader_options() {
    use ncl_object::{FunctionObject, ObjectError, make_string, set_symbol_value};

    for (name, value) in [
        ("*READ-BASE*", Word::NIL),
        ("*READ-BASE*", Word::fixnum(-1)),
        ("*READTABLE*", Word::NIL),
        ("*PACKAGE*", Word::NIL),
        ("*READ-DEFAULT-FLOAT-FORMAT*", Word::NIL),
        ("*READ-DEFAULT-FLOAT-FORMAT*", Word::TRUE),
    ] {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_reader::register(&runtime).unwrap();
        let common_lisp = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
        let package = Package::from_word(common_lisp);
        let (current_package, _) = package.intern(&mut ctx, &runtime, "*PACKAGE*").unwrap();
        set_symbol_value(&mut ctx, current_package, user).unwrap();
        let (special, _) = package.intern(&mut ctx, &runtime, name).unwrap();
        set_symbol_value(&mut ctx, special, value).unwrap();
        let input = make_string(&mut ctx, &runtime, &['1']).unwrap();
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .unwrap();
        assert_eq!(
            runtime.call_builtin(
                &mut ctx,
                FunctionObject::try_from(function).unwrap(),
                &[input]
            ),
            Err(ObjectError::TypeError),
            "{name}={value:?}"
        );
    }
}

#[test]
fn set_readtable_requires_a_registered_context() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    let readtable = options.readtable();

    assert_eq!(
        options.set_readtable(&ThreadContext::new(), readtable),
        Err(ncl_object::ObjectError::Layout)
    );
}

#[test]
fn read_from_string_builtin_rejects_a_start_past_the_end() {
    use ncl_object::{FunctionObject, ObjectError, make_string};

    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_reader::register(&runtime).unwrap();
    let keyword = runtime.find_package(&ctx, "KEYWORD").unwrap();
    let keyword = Package::from_word(keyword);
    let (start, _) = keyword.intern(&mut ctx, &runtime, "START").unwrap();
    let (end, _) = keyword.intern(&mut ctx, &runtime, "END").unwrap();
    let input = make_string(&mut ctx, &runtime, &['1']).unwrap();
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
        .unwrap();

    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            FunctionObject::try_from(function).unwrap(),
            &[
                input,
                Word::NIL,
                Word::NIL,
                start,
                Word::fixnum(1),
                end,
                Word::fixnum(0),
            ]
        ),
        Err(ObjectError::TypeError)
    );
}
