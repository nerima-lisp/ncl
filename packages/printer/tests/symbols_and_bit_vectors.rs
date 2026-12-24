#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! Package prefixes relative to `*package*`, name escaping, and bit vector syntax.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, Package, Runtime, ThreadContext, Word, allocate, make_simple_vector,
    make_specialized_array, make_string, make_structure, make_symbol, package as package_offset,
    put, readtable_offset, set_symbol_value, widetag,
};
use ncl_printer::{PrintCase, PrintError, PrintOptions, StringSink, write};

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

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
    let package = runtime.ensure_package(ctx, package).unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

fn set_current_package(runtime: &Runtime, ctx: &mut ThreadContext, value: Word) {
    let variable = intern(runtime, ctx, "COMMON-LISP", "*PACKAGE*");
    set_symbol_value(ctx, variable, value).unwrap();
}

#[test]
fn a_symbol_accessible_in_the_current_package_has_no_prefix() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let own = intern(&runtime, &mut ctx, "PRINT-HOME", "OWN");
    let home = runtime.find_package(&ctx, "PRINT-HOME").unwrap();
    set_current_package(&runtime, &mut ctx, home);
    assert_eq!(print(&runtime, &mut ctx, own, &options), "OWN");

    let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
    set_current_package(&runtime, &mut ctx, user);
    let inherited = intern(&runtime, &mut ctx, "COMMON-LISP", "CAR");
    assert_eq!(print(&runtime, &mut ctx, inherited, &options), "CAR");
}

#[test]
fn nil_and_t_follow_the_accessibility_of_their_names() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let constants = [(Word::NIL, "NIL"), (Word::TRUE, "T")];
    for (constant, name) in constants {
        assert_eq!(print(&runtime, &mut ctx, constant, &options), name);
    }

    for (_, name) in constants {
        intern(&runtime, &mut ctx, "COMMON-LISP", name);
    }
    let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
    set_current_package(&runtime, &mut ctx, user);
    let readable = options.with_readably(true);
    let downcase = options.with_case(PrintCase::Downcase);
    for (constant, name) in constants {
        assert_eq!(print(&runtime, &mut ctx, constant, &options), name);
        assert_eq!(print(&runtime, &mut ctx, constant, &readable), name);
        assert_eq!(
            print(&runtime, &mut ctx, constant, &downcase),
            name.to_lowercase()
        );
    }

    let empty = runtime.ensure_package(&mut ctx, "PRINT-EMPTY").unwrap();
    set_current_package(&runtime, &mut ctx, empty);
    for (constant, name) in constants {
        let expected = format!("COMMON-LISP:{name}");
        assert_eq!(print(&runtime, &mut ctx, constant, &options), expected);
        let raw = options.with_escape(false);
        assert_eq!(print(&runtime, &mut ctx, constant, &raw), name);
    }
}

#[test]
fn an_inaccessible_symbol_shows_whether_it_is_external() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let internal = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "FOO");
    let external = intern(&runtime, &mut ctx, "COMMON-LISP", "CAR");
    let keyword = intern(&runtime, &mut ctx, "KEYWORD", "FOO");
    let empty = runtime.ensure_package(&mut ctx, "PRINT-EMPTY").unwrap();
    set_current_package(&runtime, &mut ctx, empty);
    for (symbol, expected) in [
        (internal, "COMMON-LISP-USER::FOO"),
        (external, "COMMON-LISP:CAR"),
        (keyword, ":FOO"),
    ] {
        assert_eq!(print(&runtime, &mut ctx, symbol, &options), expected);
    }
}

#[test]
fn a_symbol_shadowed_by_the_current_package_keeps_its_prefix() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let other = intern(&runtime, &mut ctx, "PRINT-HOME", "SAME");
    let own = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "SAME");
    assert_eq!(
        print(&runtime, &mut ctx, other, &options),
        "PRINT-HOME::SAME"
    );
    assert_eq!(print(&runtime, &mut ctx, own, &options), "SAME");
}

#[test]
fn a_current_package_that_is_not_a_package_falls_back_to_the_user_package() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let symbol = intern(&runtime, &mut ctx, "COMMON-LISP-USER", "FOO");
    for value in [Word::UNBOUND, Word::NIL, Word::fixnum(1)] {
        set_current_package(&runtime, &mut ctx, value);
        assert_eq!(print(&runtime, &mut ctx, symbol, &options), "FOO");
    }
}

#[test]
fn prefixes_are_omitted_without_escaping() {
    let (runtime, mut ctx) = context();
    let plain = PrintOptions::new().with_escape(false);
    let other = intern(&runtime, &mut ctx, "PRINT-HOME", "FOO");
    let keyword = intern(&runtime, &mut ctx, "KEYWORD", "FOO");
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O']).unwrap();
    let uninterned = make_symbol(&mut ctx, &runtime, name).unwrap();
    for (symbol, readable) in [
        (other, "PRINT-HOME::FOO"),
        (keyword, ":FOO"),
        (uninterned, "#:FOO"),
    ] {
        assert_eq!(print(&runtime, &mut ctx, symbol, &plain), "FOO");
        let options = plain.with_gensym(false).with_readably(true);
        assert_eq!(print(&runtime, &mut ctx, symbol, &options), readable);
    }
}

fn print_name(name: &str, options: &PrintOptions) -> String {
    let (runtime, mut ctx) = context();
    let symbol = intern(&runtime, &mut ctx, "COMMON-LISP-USER", name);
    print(&runtime, &mut ctx, symbol, options)
}

#[test]
fn names_that_would_read_as_something_else_are_escaped() {
    let options = PrintOptions::new();
    for name in [
        "", ".", "..", "A:B", ":X", "1", "-1", "+1.", ".5", "1/2", "-1/2", "1E5", "1.5E-3", "1A",
        "1A2", "1_000", "^1",
    ] {
        assert_eq!(print_name(name, &options), format!("|{name}|"));
    }
}

#[test]
fn names_that_are_not_potential_numbers_are_not_escaped() {
    let options = PrintOptions::new();
    for name in [
        "+", "-", "/", "1+", "1-", "A1", "E5", "/1", "1AB", "1.AB", "1=2", "A.B", "...A", "_", "^",
        "FACE",
    ] {
        assert_eq!(print_name(name, &options), name);
    }
}

#[test]
fn letters_are_digits_when_the_print_base_allows_them() {
    let options = PrintOptions::new().with_base(16);
    for (name, expected) in [
        ("FACE", "|FACE|"),
        ("-A/B", "|-A/B|"),
        ("1AB", "|1AB|"),
        ("1G", "|1G|"),
        ("1AG", "1AG"),
        ("FA.CE", "FA.CE"),
        ("GAFFE", "GAFFE"),
    ] {
        assert_eq!(print_name(name, &options), expected);
    }
}

#[test]
fn escaping_follows_what_the_reader_makes_of_the_printed_case() {
    let options = PrintOptions::new();
    for (name, case, expected) in [
        ("FOO-BAR", PrintCase::Upcase, "FOO-BAR"),
        ("FOO-BAR", PrintCase::Downcase, "foo-bar"),
        ("FOO-BAR", PrintCase::Capitalize, "Foo-Bar"),
        ("Foo", PrintCase::Upcase, "|Foo|"),
        ("Foo", PrintCase::Downcase, "|Foo|"),
        ("Foo", PrintCase::Capitalize, "|Foo|"),
        ("1E5", PrintCase::Downcase, "|1E5|"),
        ("\u{c9}", PrintCase::Upcase, "\u{c9}"),
        ("\u{c9}", PrintCase::Downcase, "|\u{c9}|"),
    ] {
        assert_eq!(print_name(name, &options.with_case(case)), expected);
    }
}

#[test]
fn a_structure_name_has_the_prefix_of_its_symbol() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let name = intern(&runtime, &mut ctx, "PRINT-HOME", "POINT");
    let slots = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    let class = [name, Word::NIL, Word::NIL, Word::NIL, slots];
    let class = make_simple_vector(&mut ctx, &runtime, &class).unwrap();
    let layout = runtime.register_structure_layout(0).unwrap();
    runtime
        .register_structure_class_with_parent(&mut ctx, layout, None, name, class)
        .unwrap();
    let structure = make_structure(&mut ctx, &runtime, layout, &[]).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, structure, &options),
        "#S(PRINT-HOME::POINT)"
    );
    let home = runtime.find_package(&ctx, "PRINT-HOME").unwrap();
    set_current_package(&runtime, &mut ctx, home);
    assert_eq!(print(&runtime, &mut ctx, structure, &options), "#S(POINT)");
}

fn bits(runtime: &Runtime, ctx: &mut ThreadContext, values: &[i64]) -> Word {
    let values: Vec<Word> = values.iter().copied().map(Word::fixnum).collect();
    make_specialized_array(ctx, runtime, ArrayElementType::Bit, &values).unwrap()
}

const BIT_ARRAY: ArrayOptions = ArrayOptions {
    element_type: ArrayElementType::Bit,
    initial_element: Word::fixnum(0),
    adjustable: false,
    fill_pointer: None,
    displaced_to: None,
    displaced_index_offset: 0,
};

#[test]
fn bit_vectors_print_their_active_bits() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let empty = bits(&runtime, &mut ctx, &[]);
    assert_eq!(print(&runtime, &mut ctx, empty, &options), "#*");
    let simple = bits(&runtime, &mut ctx, &[0, 0, 1, 1, 0, 1]);
    assert_eq!(print(&runtime, &mut ctx, simple, &options), "#*001101");
    for (length, array, expected) in [
        (
            4,
            ArrayOptions {
                displaced_to: Some(simple),
                displaced_index_offset: 1,
                ..BIT_ARRAY
            },
            "#*0110",
        ),
        (
            6,
            ArrayOptions {
                displaced_to: Some(simple),
                fill_pointer: Some(3),
                ..BIT_ARRAY
            },
            "#*001",
        ),
        (
            3,
            ArrayOptions {
                initial_element: Word::fixnum(1),
                adjustable: true,
                ..BIT_ARRAY
            },
            "#*111",
        ),
    ] {
        let vector = make_array(&mut ctx, &runtime, &[length], array).unwrap();
        assert_eq!(print(&runtime, &mut ctx, vector, &options), expected);
    }
}

#[test]
fn only_vectors_of_bits_use_the_bit_vector_syntax() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new();
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], BIT_ARRAY).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, matrix, &options),
        "#2A((0 0) (0 0))"
    );
    let general = ArrayOptions {
        element_type: ArrayElementType::T,
        ..BIT_ARRAY
    };
    let general = make_array(&mut ctx, &runtime, &[2], general).unwrap();
    assert_eq!(print(&runtime, &mut ctx, general, &options), "#(0 0)");
}

#[test]
fn length_and_level_do_not_abbreviate_bit_vectors() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_length(Some(1)).with_level(Some(0));
    let simple = bits(&runtime, &mut ctx, &[1, 1, 0, 1]);
    let adjustable = ArrayOptions {
        adjustable: true,
        ..BIT_ARRAY
    };
    let adjustable = make_array(&mut ctx, &runtime, &[3], adjustable).unwrap();
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], BIT_ARRAY).unwrap();
    for (object, expected) in [(simple, "#*1101"), (adjustable, "#*000"), (matrix, "#")] {
        assert_eq!(print(&runtime, &mut ctx, object, &options), expected);
    }
    let nested = make_simple_vector(&mut ctx, &runtime, &[simple]).unwrap();
    assert_eq!(
        print(&runtime, &mut ctx, nested, &options.with_level(Some(1))),
        "#(#*1101)"
    );
}

#[test]
fn bit_vectors_are_opaque_when_arrays_are_not_printed() {
    let (runtime, mut ctx) = context();
    let options = PrintOptions::new().with_array(false);
    let simple = bits(&runtime, &mut ctx, &[1]);
    let adjustable = ArrayOptions {
        adjustable: true,
        ..BIT_ARRAY
    };
    let adjustable = make_array(&mut ctx, &runtime, &[1], adjustable).unwrap();
    for object in [simple, adjustable] {
        assert!(print(&runtime, &mut ctx, object, &options).starts_with("#<"));
        let mut sink = StringSink::new();
        let readably = options.with_readably(true);
        let error = write(&mut ctx, &runtime, object, &mut sink, &readably).unwrap_err();
        assert_eq!(error, PrintError::NotReadable(object));
    }
}

fn set_readtable_case(runtime: &Runtime, ctx: &mut ThreadContext, mode: i64) {
    let table = allocate(ctx, runtime, widetag::READTABLE, 3).unwrap();
    put(ctx, table, readtable_offset::CASE, Word::fixnum(mode)).unwrap();
    let variable = intern(runtime, ctx, "COMMON-LISP", "*READTABLE*");
    set_symbol_value(ctx, variable, table).unwrap();
}

/// The table of CLHS 22.1.3.3.2.1, for `ZEBRA`, `Zebra` and `zebra`.
#[test]
fn the_readtable_case_selects_the_letters_print_case_converts() {
    use PrintCase::{Capitalize, Downcase, Upcase};
    let plain = ["ZEBRA", "Zebra", "zebra"];
    let inverted = ["zebra", "Zebra", "ZEBRA"];
    for (mode, case, expected) in [
        (0, Upcase, plain),
        (0, Downcase, ["zebra", "zebra", "zebra"]),
        (0, Capitalize, ["Zebra", "Zebra", "zebra"]),
        (1, Upcase, ["ZEBRA", "ZEBRA", "ZEBRA"]),
        (1, Downcase, plain),
        (1, Capitalize, ["ZEBRA", "Zebra", "Zebra"]),
        (2, Upcase, plain),
        (2, Downcase, plain),
        (2, Capitalize, plain),
        (3, Upcase, inverted),
        (3, Downcase, inverted),
        (3, Capitalize, inverted),
    ] {
        let (runtime, mut ctx) = context();
        set_readtable_case(&runtime, &mut ctx, mode);
        let options = PrintOptions::new().with_escape(false).with_case(case);
        for (name, expected) in plain.into_iter().zip(expected) {
            let symbol = intern(&runtime, &mut ctx, "COMMON-LISP-USER", name);
            let printed = print(&runtime, &mut ctx, symbol, &options);
            assert_eq!(printed, expected, "{name} {mode} {case:?}");
        }
    }
}

#[test]
fn escaping_follows_the_readtable_case() {
    for (mode, name, expected) in [
        (1, "zebra", "ZEBRA"),
        (1, "ZEBRA", "|ZEBRA|"),
        (2, "Zebra", "Zebra"),
        (3, "ZEBRA", "zebra"),
        (3, "zebra", "ZEBRA"),
        (3, "Zebra", "Zebra"),
    ] {
        let (runtime, mut ctx) = context();
        set_readtable_case(&runtime, &mut ctx, mode);
        let symbol = intern(&runtime, &mut ctx, "COMMON-LISP-USER", name);
        let options = PrintOptions::new();
        assert_eq!(print(&runtime, &mut ctx, symbol, &options), expected);
        let readable = if name == "ZEBRA" { name } else { "|name|" };
        let readable = readable.replace("name", name);
        assert_eq!(
            print(&runtime, &mut ctx, symbol, &options.with_readably(true)),
            readable
        );
    }
}

#[test]
fn a_symbol_of_a_deleted_package_prints_without_a_home() {
    let (runtime, mut ctx) = context();
    let symbol = intern(&runtime, &mut ctx, "PRINT-DELETED", "FOO");
    let package = runtime.find_package(&ctx, "PRINT-DELETED").unwrap();
    put(&mut ctx, package, package_offset::NAME, Word::NIL).unwrap();
    let options = PrintOptions::new();
    assert_eq!(print(&runtime, &mut ctx, symbol, &options), "#:FOO");
    let bare = options.with_gensym(false);
    assert_eq!(print(&runtime, &mut ctx, symbol, &bare), "FOO");
}
