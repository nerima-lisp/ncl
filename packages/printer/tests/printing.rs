#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! Printing tests for each object kind and the `*print-*` options.
//!
//! `ncl-reader` is not on `main` yet, so readable output is checked against
//! fixed expected strings rather than by reading it back. The round-trip test
//! lands when L2 does.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, Package, Runtime, ThreadContext, Word, make_bignum_from_i128, make_complex,
    make_cons, make_double, make_instance, make_ratio, make_simple_vector, make_specialized_array,
    make_string, make_symbol, rplacd, set_symbol_special, set_symbol_value,
};
use ncl_printer::{CharSink, PrintCase, PrintError, PrintOptions, StringSink, write};

fn print(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: Word,
    options: &PrintOptions,
) -> String {
    let mut sink = StringSink::new();
    write(ctx, runtime, object, &mut sink, options).unwrap();
    sink.into_string()
}

fn intern(runtime: &Runtime, ctx: &mut ThreadContext, package: &str, name: &str) -> Word {
    let package = runtime.find_package(ctx, package).unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, values: &[Word]) -> Word {
    let mut result = Word::NIL;
    for value in values.iter().rev() {
        result = make_cons(ctx, runtime, *value, result).unwrap();
    }
    result
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    make_string(ctx, runtime, &text.chars().collect::<Vec<char>>()).unwrap()
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

#[test]
fn prints_fixnums_in_every_base() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    assert_eq!(
        print(&runtime, &mut ctx, Word::fixnum(255), &options),
        "255"
    );
    assert_eq!(
        print(&runtime, &mut ctx, Word::fixnum(-10), &options),
        "-10"
    );
    assert_eq!(
        print(&runtime, &mut ctx, Word::fixnum(255), &options.with_base(2)),
        "11111111"
    );
    assert_eq!(
        print(&runtime, &mut ctx, Word::fixnum(255), &options.with_base(8)),
        "377"
    );
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::fixnum(255),
            &options.with_base(16)
        ),
        "FF"
    );
}

#[test]
fn prints_radix_prefixes() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::fixnum(255),
            &options.with_base(16).with_radix(true)
        ),
        "#xFF"
    );
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::fixnum(255),
            &options.with_base(2).with_radix(true)
        ),
        "#b11111111"
    );
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::fixnum(255),
            &options.with_base(10).with_radix(true)
        ),
        "255."
    );
}

#[test]
fn prints_bignums_ratios_floats_and_complexes() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let big =
        make_bignum_from_i128(&mut ctx, &runtime, 123_456_789_012_345_678_901_234_567_890).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, big.as_word(), &options),
        "123456789012345678901234567890"
    );
    let negative = make_bignum_from_i128(&mut ctx, &runtime, -9_876_543_210_987_654_321).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, negative.as_word(), &options),
        "-9876543210987654321"
    );
    let ratio = make_ratio(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2)).unwrap();
    assert_eq!(print(&runtime, &mut ctx, ratio.as_word(), &options), "1/2");
    let double = make_double(&mut ctx, &runtime, 1.5).unwrap();
    assert_eq!(print(&runtime, &mut ctx, double.as_word(), &options), "1.5");
    let whole = make_double(&mut ctx, &runtime, 2.0).unwrap();
    assert_eq!(print(&runtime, &mut ctx, whole.as_word(), &options), "2.0");
    let complex = make_complex(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2)).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, complex.as_word(), &options),
        "#C(1 2)"
    );
}

#[test]
fn prints_characters_and_strings() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let upper_a = Word::character(u32::from('A'));
    assert_eq!(print(&runtime, &mut ctx, upper_a, &options), "#\\A");
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::character(u32::from(' ')),
            &options
        ),
        "#\\ "
    );
    assert_eq!(
        print(&runtime, &mut ctx, upper_a, &options.with_escape(false)),
        "A"
    );
    let text = string(&runtime, &mut ctx, "hi");
    assert_eq!(print(&runtime, &mut ctx, text, &options), "\"hi\"");
    assert_eq!(
        print(&runtime, &mut ctx, text, &options.with_escape(false)),
        "hi"
    );
    let quoted = string(&runtime, &mut ctx, "a\"b");
    assert_eq!(print(&runtime, &mut ctx, quoted, &options), "\"a\\\"b\"");
}

#[test]
fn prints_symbols_with_package_prefixes() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let car = intern(&runtime, &mut ctx, "COMMON-LISP", "CAR");
    assert_eq!(print(&runtime, &mut ctx, car, &options), "CAR");
    let foo = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "FOO");
    assert_eq!(print(&runtime, &mut ctx, foo, &options), "FOO");
    let keyword = intern(&runtime, &mut ctx, "KEYWORD", "BAR");
    assert_eq!(print(&runtime, &mut ctx, keyword, &options), ":BAR");
}

#[test]
fn prints_symbol_names_with_escaping_and_case() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let lower = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "lower");
    assert_eq!(print(&runtime, &mut ctx, lower, &options), "|lower|");
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            lower,
            &options.with_case(PrintCase::Downcase)
        ),
        "|lower|"
    );
    let name = string(&runtime, &mut ctx, "UNINTERNED");
    let uninterned = make_symbol(&mut ctx, &runtime, name).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, uninterned, &options),
        "#:UNINTERNED"
    );
    assert_eq!(
        print(&runtime, &mut ctx, uninterned, &options.with_gensym(false)),
        "UNINTERNED"
    );
}

#[test]
fn prints_cons_forms() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let one = Word::fixnum(1);
    let proper = list(&runtime, &mut ctx, &[one, Word::fixnum(2), Word::fixnum(3)]);
    assert_eq!(print(&runtime, &mut ctx, proper, &options), "(1 2 3)");
    let dotted = make_cons(&mut ctx, &runtime, one, Word::fixnum(2)).unwrap();
    assert_eq!(print(&runtime, &mut ctx, dotted, &options), "(1 . 2)");
    assert_eq!(
        print(&runtime, &mut ctx, proper, &options.with_length(Some(2))),
        "(1 2 ...)"
    );
    assert_eq!(
        print(&runtime, &mut ctx, proper, &options.with_length(Some(0))),
        "(...)"
    );
}

#[test]
fn prints_lists_with_nil_elements() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let nil = Word::NIL;
    let one = Word::fixnum(1);
    for (values, expected) in [
        (vec![], "NIL"),
        (vec![nil], "(NIL)"),
        (vec![nil, one], "(NIL 1)"),
        (vec![nil, nil], "(NIL NIL)"),
        (vec![one, nil], "(1 NIL)"),
        (vec![nil, one, nil], "(NIL 1 NIL)"),
    ] {
        let value = list(&runtime, &mut ctx, &values);
        assert_eq!(print(&runtime, &mut ctx, value, &options), expected);
    }
}

#[test]
fn prints_quote_abbreviations() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let quote = intern(&runtime, &mut ctx, "COMMON-LISP", "QUOTE");
    let quoted = list(&runtime, &mut ctx, &[quote, Word::fixnum(1)]);
    assert_eq!(print(&runtime, &mut ctx, quoted, &options), "'1");
    let function = intern(&runtime, &mut ctx, "COMMON-LISP", "FUNCTION");
    let named = list(&runtime, &mut ctx, &[function, Word::fixnum(1)]);
    assert_eq!(print(&runtime, &mut ctx, named, &options), "#'1");
}

#[test]
fn print_level_truncates_nesting() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let inner = list(&runtime, &mut ctx, &[Word::fixnum(1)]);
    let outer = list(&runtime, &mut ctx, &[inner]);
    assert_eq!(
        print(&runtime, &mut ctx, outer, &options.with_level(Some(1))),
        "(#)"
    );
    assert_eq!(
        print(&runtime, &mut ctx, outer, &options.with_level(Some(2))),
        "((1))"
    );
    let outermost = list(&runtime, &mut ctx, &[outer]);
    assert_eq!(
        print(&runtime, &mut ctx, outermost, &options.with_level(Some(2))),
        "((#))"
    );
}

#[test]
fn prints_vectors() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let vector =
        make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)]).unwrap();
    assert_eq!(print(&runtime, &mut ctx, vector, &options), "#(1 2)");
    let opaque = print(&runtime, &mut ctx, vector, &options.with_array(false));
    assert!(opaque.starts_with("#<VECTOR "), "{opaque}");
}

#[test]
fn prints_specialized_arrays() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let array = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Fixnum,
        &[Word::fixnum(1), Word::fixnum(2)],
    )
    .unwrap();
    assert_eq!(print(&runtime, &mut ctx, array, &options), "#(1 2)");
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            array,
            &options.with_vector_length(Some(1))
        ),
        "#(1 ...)"
    );
}

#[test]
fn prints_non_simple_arrays_by_rank() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let array = make_array(
        &mut ctx,
        &runtime,
        &[2, 2],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(0),
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, array, &options),
        "#2A((0 0) (0 0))"
    );
}

#[test]
fn print_circle_labels_shared_structure() {
    let (runtime, mut ctx) = context();
    let shared = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).unwrap();
    let outer = list(&runtime, &mut ctx, &[shared, shared]);
    let options = PrintOptions::new().with_circle(true);
    assert_eq!(print(&runtime, &mut ctx, outer, &options), "(#1=(1) #1#)");
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            outer,
            &PrintOptions::new()
                .with_circle(true)
                .with_circle_not_shared(true)
        ),
        "((1) (1))"
    );
}

#[test]
fn print_circle_labels_cycles() {
    let (runtime, mut ctx) = context();
    let node = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).unwrap();
    rplacd(&mut ctx, node, node).unwrap();
    let options = PrintOptions::new().with_circle(true);
    assert_eq!(print(&runtime, &mut ctx, node, &options), "#1=(1 . #1#)");
}

#[test]
fn print_circle_labels_repeated_uninterned_symbols() {
    let (runtime, mut ctx) = context();
    let name = string(&runtime, &mut ctx, "X");
    let symbol = make_symbol(&mut ctx, &runtime, name).unwrap();
    let pair = make_cons(&mut ctx, &runtime, symbol, symbol).unwrap();
    let options = PrintOptions::new().with_circle(true);
    assert_eq!(print(&runtime, &mut ctx, pair, &options), "(#1=#:X . #1#)");
    assert_eq!(
        print(&runtime, &mut ctx, pair, &PrintOptions::new()),
        "(#:X . #:X)"
    );
    let interned = intern(&runtime, &mut ctx, "COMMON-LISP", "CAR");
    let pair = make_cons(&mut ctx, &runtime, interned, interned).unwrap();
    assert_eq!(print(&runtime, &mut ctx, pair, &options), "(CAR . CAR)");
}

#[test]
fn a_cycle_without_print_circle_is_an_error() {
    let (runtime, mut ctx) = context();
    let node = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).unwrap();
    rplacd(&mut ctx, node, node).unwrap();
    let mut sink = StringSink::new();
    let error = write(&mut ctx, &runtime, node, &mut sink, &PrintOptions::new()).unwrap_err();
    assert_eq!(error, PrintError::Circularity);
}

#[test]
fn readable_output_is_reader_syntax() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_readably(true);
    assert_eq!(print(&runtime, &mut ctx, Word::fixnum(42), &options), "42");
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::character(u32::from('A')),
            &options
        ),
        "#\\A"
    );
    let text = string(&runtime, &mut ctx, "hi");
    assert_eq!(print(&runtime, &mut ctx, text, &options), "\"hi\"");
    let list = list(&runtime, &mut ctx, &[Word::fixnum(1), Word::fixnum(2)]);
    assert_eq!(print(&runtime, &mut ctx, list, &options), "(1 2)");
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)]).unwrap();
    assert_eq!(print(&runtime, &mut ctx, vector, &options), "#(1)");
}

#[test] // CLHS 22.4 *PRINT-READABLY*: a variable that prevents readable output is ignored.
fn unreadable_objects_are_rejected_when_readable() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_readably(true).with_array(false);
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)]).unwrap();
    assert_eq!(print(&runtime, &mut ctx, vector, &options), "#(1)");
    let instance = make_instance(&mut ctx, &runtime, Word::NIL, &[])
        .unwrap()
        .into();
    let mut sink = StringSink::new();
    let error = write(&mut ctx, &runtime, instance, &mut sink, &options).unwrap_err();
    assert_eq!(error, PrintError::NotReadable(instance));
}

#[test]
fn register_marks_owned_variables_special() {
    let (runtime, mut ctx) = context();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    let readably = intern(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-READABLY*");
    assert!(ncl_object::symbol_is_special(&ctx, readably).unwrap());
    let dispatch = intern(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-PPRINT-DISPATCH*");
    assert!(ncl_object::symbol_is_special(&ctx, dispatch).unwrap());
    assert_ne!(ncl_object::symbol_value(&ctx, dispatch).unwrap(), Word::NIL);
}

#[test]
fn options_come_from_the_ambient_variables() {
    let (runtime, mut ctx) = context();
    let escape = intern(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-ESCAPE*");
    set_symbol_special(&mut ctx, escape, true).unwrap();
    set_symbol_value(&mut ctx, escape, Word::NIL).unwrap();
    let base = intern(&runtime, &mut ctx, "COMMON-LISP", "*PRINT-BASE*");
    set_symbol_special(&mut ctx, base, true).unwrap();
    set_symbol_value(&mut ctx, base, Word::fixnum(16)).unwrap();
    let options = PrintOptions::from_specials(&mut ctx, &runtime);
    assert!(!options.escape());
    assert_eq!(options.base().get(), 16);
}

#[test]
fn copy_dispatch_rejects_a_dotted_table() {
    let (runtime, mut ctx) = context();
    let table = ncl_object::make_cons(&mut ctx, &runtime, Word::TRUE, Word::fixnum(1)).unwrap();
    assert!(matches!(
        ncl_printer::copy_pprint_dispatch(&mut ctx, &runtime, table),
        Err(ncl_object::ObjectError::TypeError)
    ));
}

#[test]
fn dispatch_table_survives_gc_stress() {
    let (runtime, mut ctx) = context();
    ctx.set_gc_stress(true);
    let table = ncl_printer::set_pprint_dispatch(
        &mut ctx,
        &runtime,
        Word::TRUE,
        Word::fixnum(7),
        Word::NIL,
    )
    .unwrap();
    let copied = ncl_printer::copy_pprint_dispatch(&mut ctx, &runtime, table).unwrap();
    let found = ncl_printer::pprint_dispatch(&mut ctx, &runtime, Word::fixnum(9), copied).unwrap();
    assert_eq!(found, Word::fixnum(7));
}

#[test]
fn print_level_applies_only_to_objects_with_components() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let inner = list(&runtime, &mut ctx, &[Word::fixnum(3)]);
    let outer = list(&runtime, &mut ctx, &[Word::fixnum(1), inner]);
    assert_eq!(
        print(&runtime, &mut ctx, outer, &options.with_level(Some(1))),
        "(1 #)"
    );
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            Word::fixnum(7),
            &options.with_level(Some(0))
        ),
        "7"
    );
    assert_eq!(
        print(&runtime, &mut ctx, outer, &options.with_level(Some(0))),
        "#"
    );
}

#[test]
fn ratios_take_one_radix_prefix() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_radix(true);
    let ratio = make_ratio(&mut ctx, &runtime, Word::fixnum(-3), Word::fixnum(4)).unwrap();
    for (base, expected) in [(2, "#b-11/100"), (10, "#10r-3/4"), (16, "#x-3/4")] {
        assert_eq!(
            print(
                &runtime,
                &mut ctx,
                ratio.as_word(),
                &options.with_base(base)
            ),
            expected
        );
    }
    assert_eq!(
        print(
            &runtime,
            &mut ctx,
            ratio.as_word(),
            &options.with_level(Some(0))
        ),
        "#10r-3/4"
    );
}

/// A sink that accepts `remaining` characters and then refuses every write.
struct LimitedSink {
    remaining: usize,
}

impl CharSink for LimitedSink {
    fn write_char(&mut self, _character: char) -> Result<(), PrintError> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| PrintError::Sink("full".to_string()))?;
        Ok(())
    }
}

#[test]
fn ratio_printing_reports_a_sink_failure_at_every_position() {
    let (runtime, mut ctx) = context();
    let ratio = make_ratio(&mut ctx, &runtime, Word::fixnum(-3), Word::fixnum(4)).unwrap();
    for base in [10, 16] {
        let options = PrintOptions::new().with_radix(true).with_base(base);
        let length = print(&runtime, &mut ctx, ratio.as_word(), &options).len();
        for remaining in 0..length {
            let mut sink = LimitedSink { remaining };
            assert_eq!(
                write(&mut ctx, &runtime, ratio.as_word(), &mut sink, &options),
                Err(PrintError::Sink("full".to_string()))
            );
        }
    }
}

fn array_of(runtime: &Runtime, ctx: &mut ThreadContext, dimensions: &[usize], fill: Word) -> Word {
    make_array(
        ctx,
        runtime,
        dimensions,
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: fill,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap()
}

#[test]
fn multidimensional_arrays_nest_one_list_per_dimension() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let cases: [(&[usize], &str); 4] = [
        (&[], "#0A7"),
        (&[2, 1, 2], "#3A(((7 7)) ((7 7)))"),
        (&[2, 0], "#2A(() ())"),
        (&[0, 2], "#2A()"),
    ];
    for (dimensions, expected) in cases {
        let array = array_of(&runtime, &mut ctx, dimensions, Word::fixnum(7));
        assert_eq!(print(&runtime, &mut ctx, array, &options), expected);
    }
}

#[test]
fn array_dimensions_count_toward_print_level_and_length() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let element = list(&runtime, &mut ctx, &[Word::fixnum(3)]);
    let array = array_of(&runtime, &mut ctx, &[2, 2], element);
    for (level, expected) in [(0, "#"), (1, "#2A(# #)"), (2, "#2A((# #) (# #))")] {
        assert_eq!(
            print(&runtime, &mut ctx, array, &options.with_level(Some(level))),
            expected
        );
    }
    assert_eq!(
        print(&runtime, &mut ctx, array, &options.with_length(Some(1))),
        "#2A(((3) ...) ...)"
    );
    let scalar = array_of(&runtime, &mut ctx, &[], element);
    assert_eq!(
        print(&runtime, &mut ctx, scalar, &options.with_level(Some(1))),
        "#0A#"
    );
    let outer = list(&runtime, &mut ctx, &[array, Word::fixnum(1)]);
    assert_eq!(
        print(&runtime, &mut ctx, outer, &options.with_level(Some(2))),
        "(#2A(# #) 1)"
    );
}

#[test]
fn nested_array_printing_reports_a_sink_failure_at_every_position() {
    let (runtime, mut ctx) = context();
    let array = array_of(&runtime, &mut ctx, &[2, 2], Word::fixnum(7));
    for level in [None, Some(1)] {
        let options = PrintOptions::new().with_level(level);
        let length = print(&runtime, &mut ctx, array, &options).len();
        for remaining in 0..length {
            let mut sink = LimitedSink { remaining };
            assert_eq!(
                write(&mut ctx, &runtime, array, &mut sink, &options),
                Err(PrintError::Sink("full".to_string()))
            );
        }
    }
}

#[test]
fn unreadable_object_printing_reports_a_sink_failure_at_every_position() {
    let (runtime, mut ctx) = context();
    let package = runtime.ensure_package(&mut ctx, "W1-SINK").unwrap();
    let options = PrintOptions::new();
    let length = print(&runtime, &mut ctx, package, &options).len();
    for remaining in 0..length {
        let mut sink = LimitedSink { remaining };
        assert_eq!(
            write(&mut ctx, &runtime, package, &mut sink, &options),
            Err(PrintError::Sink("full".to_string()))
        );
    }
}

#[test]
fn floats_outside_the_positional_range_print_an_exponent() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    // CLHS 22.1.3.1.3: positional for zero and 10^-3 <= |x| < 10^7.
    for (value, expected) in [
        (0.0, "0.0"),
        (-0.0, "-0.0"),
        (0.001, "0.001"),
        (0.000_999, "9.99E-4"),
        (9_999_999.0, "9999999.0"),
        (9_999_999.5, "9999999.5"),
        (1e7, "1.0E7"),
        (-1e7, "-1.0E7"),
        (12_345_678.9, "1.23456789E7"),
        (-1.5e-5, "-1.5E-5"),
        (f64::MAX, "1.7976931348623157E308"),
        (5e-324, "5.0E-324"),
        (f64::NEG_INFINITY, "#<DOUBLE-FLOAT -Infinity>"),
        (f64::NAN, "#<DOUBLE-FLOAT NaN>"),
    ] {
        let double = make_double(&mut ctx, &runtime, value).unwrap();
        assert_eq!(
            print(&runtime, &mut ctx, double.as_word(), &options),
            expected
        );
    }
}
