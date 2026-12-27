//! Circular forms are refused instead of being walked without end.

use ncl_arrays::{ArrayElementType, ArrayOptions, array_row_major_set, make_array};
use ncl_compiler_front::form::{UninternedTable, literal};
use ncl_compiler_front::{Expr, FormExpander, FrontError, MacroRegistry};
use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, make_specialized_array};
use ncl_reader::{ReadOptions, read_from_string};

fn expand(source: &str) -> Result<Expr, FrontError> {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_reader::register(&runtime, &mut ctx).unwrap_or_else(|error| panic!("reader: {error:?}"));
    let mut options = ReadOptions::standard(&mut ctx, &runtime)
        .unwrap_or_else(|error| panic!("options: {error:?}"));
    options
        .set_current_package("COMMON-LISP")
        .unwrap_or_else(|error| panic!("package: {error:?}"));
    let form = read_from_string(&mut ctx, &runtime, source, &options)
        .unwrap_or_else(|error| panic!("read {source}: {error:?}"))
        .unwrap_or_else(|| panic!("no form in {source}"));
    let registry = MacroRegistry::new();
    FormExpander::new(&mut ctx, &runtime, &registry).expand(form)
}

#[test]
fn a_literal_that_contains_itself_is_unsupported() {
    for source in [
        "'#1=(a . #1#)",
        "'#1=(#1# . a)",
        "'#1=(a b c d e . #1#)",
        "'(a b . #1=(c . #1#))",
        "'#1=(a (b #(c #1#)))",
        "'#1=#(#1#)",
        "'#1=#2a((1 2) (3 #1#))",
        "'(#1=(a) #1# . #2=(b . #2#))",
        "#1=#(#1#)",
    ] {
        assert_eq!(
            expand(source),
            Err(FrontError::UnsupportedLiteral),
            "{source}"
        );
    }
}

#[test]
fn a_float_array_that_contains_itself_is_unsupported() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let element_type = ArrayElementType::SingleFloat;
    let options = ArrayOptions {
        element_type,
        initial_element: Word::NIL,
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let general = make_array(&mut ctx, &runtime, &[1, 1], options)
        .unwrap_or_else(|error| panic!("array: {error:?}"));
    let general =
        HeapRootedWord::new(&ctx, general).unwrap_or_else(|error| panic!("root: {error:?}"));
    let specialized = make_specialized_array(&mut ctx, &runtime, element_type, &[Word::NIL])
        .unwrap_or_else(|error| panic!("specialized array: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    for array in [general.get(), specialized] {
        array_row_major_set(&mut ctx, array, 0, array)
            .unwrap_or_else(|error| panic!("store: {error:?}"));
        assert_eq!(
            literal(&mut ctx, &runtime, &mut table, array),
            Err(FrontError::UnsupportedLiteral)
        );
    }
}

#[test]
fn a_circular_list_is_not_a_proper_form() {
    for source in [
        "#1=(progn . #1#)",
        "#1=(progn 1 2 3 4 . #1#)",
        "(progn 1 2 3 . #1=(4 . #1#))",
        "(progn 1 . #1=(2 3 4 5 6 7 8 . #1#))",
    ] {
        assert_eq!(expand(source), Err(FrontError::ImproperList), "{source}");
    }
}

#[test]
fn a_shared_object_without_a_cycle_is_a_literal() {
    for (shared, spelled_out) in [
        ("'(#1=(a b) #1# . #1#)", "'((a b) (a b) a b)"),
        ("'#(#1=#(a) (#1# #1#))", "'#(#(a) (#(a) #(a)))"),
        ("'(#1=() #1# #())", "'(() () #())"),
    ] {
        let shared = expand(shared).unwrap_or_else(|error| panic!("{shared}: {error:?}"));
        assert_eq!(Ok(shared), expand(spelled_out), "{spelled_out}");
    }
}
