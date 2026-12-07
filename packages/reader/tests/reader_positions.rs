#![expect(clippy::unwrap_used, reason = "Tests assert on reader results.")]

//! Tests for reader source positions and delimited lists.

use ncl_object::{Package, Runtime, ThreadContext, Word, car, cdr};
use ncl_packages::RuntimePackageOperations;
use ncl_reader::{
    CharSource, ReadOptions, StringSource, read, read_delimited_list, read_preserving_whitespace,
};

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
