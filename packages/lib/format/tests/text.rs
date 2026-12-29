//! Expected FORMAT output for text and character directives.

#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect and unwrap to keep fixture failures local."
)]

use ncl_lib_format::{FormatErrorKind, execute, parse};
use ncl_object::{
    Package, Runtime, ThreadContext, Word, make_cons, make_string, set_symbol_special,
    set_symbol_value,
};
use ncl_printer::StringSink;

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("register context");
    ncl_lib_streams::register(&runtime, &mut ctx).expect("register streams");
    (runtime, ctx)
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    make_string(ctx, runtime, &text.chars().collect::<Vec<char>>()).expect("string")
}

fn run(control: &str, arguments: &[Word], ctx: &mut ThreadContext, runtime: &Runtime) -> String {
    let parsed = parse(control).expect("control");
    let mut sink = StringSink::new();
    execute(&parsed, arguments, ctx, runtime, &mut sink).expect("execute");
    sink.into_string()
}

fn set_print_special(ctx: &mut ThreadContext, runtime: &Runtime, name: &str, value: Word) {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .expect("COMMON-LISP package");
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .expect("print special");
    set_symbol_special(ctx, symbol, true).expect("mark print special");
    set_symbol_value(ctx, symbol, value).expect("set print special");
}

#[test] // CLHS 22.3.4.1/.2
fn aesthetic_and_standard_directives_apply_field_padding() {
    let (runtime, mut ctx) = context();
    let value = string(&runtime, &mut ctx, "x");
    assert_eq!(
        run("~5A|~5@A", &[value, value], &mut ctx, &runtime),
        "x    |    x"
    );
    assert_eq!(run("~5,2,1,'-A", &[value], &mut ctx, &runtime), "x-----");
}

#[test] // CLHS 22.3.1.1
fn character_directive_emits_literal_and_named_characters() {
    let (runtime, mut ctx) = context();
    let input = [
        Word::character(u32::from('a')),
        Word::character(u32::from(' ')),
        Word::character(u32::from('\n')),
    ];
    assert_eq!(
        run("~C/~:C/~@C", &input, &mut ctx, &runtime),
        "a/Space/#\\Newline"
    );
}

#[test] // CLHS 22.3.1.1
fn named_characters_format_control_and_unlisted_codepoints() {
    let (runtime, mut ctx) = context();
    for (character, expected) in [
        ('\0', "Nul"),
        ('\u{0007}', "Bel"),
        ('\u{001b}', "Esc"),
        ('\u{0008}', "Backspace"),
        ('\t', "Tab"),
        ('\n', "Newline"),
        ('\u{000c}', "Page"),
        ('\r', "Return"),
        (' ', "Space"),
        ('\u{007f}', "Rubout"),
        ('x', "x"),
    ] {
        let argument = Word::character(u32::from(character));
        assert_eq!(
            run("~:C", &[argument], &mut ctx, &runtime),
            expected,
            "{character:?}"
        );
    }
}

#[test] // CLHS 22.3.8.3
fn plural_directives_consume_or_back_up_the_correct_argument() {
    let (runtime, mut ctx) = context();
    assert_eq!(
        run(
            "~D~P",
            &[Word::fixnum(2), Word::fixnum(3)],
            &mut ctx,
            &runtime
        ),
        "2s"
    );
    let tail = string(&runtime, &mut ctx, "tail");
    assert_eq!(
        run("~P~A", &[Word::fixnum(1), tail], &mut ctx, &runtime),
        "tail"
    );
    assert_eq!(
        run(
            "~D~:P ~A",
            &[Word::fixnum(2), Word::fixnum(3)],
            &mut ctx,
            &runtime
        ),
        "2s 3"
    );
    assert_eq!(run("~@P", &[Word::fixnum(1)], &mut ctx, &runtime), "y");
    assert_eq!(
        run(
            "~D~:@P ~A",
            &[Word::fixnum(3), Word::fixnum(1)],
            &mut ctx,
            &runtime
        ),
        "3ies 1"
    );
}

#[test] // CLHS 22.3.1.2/.3, 22.3.9.3
fn line_controls_and_ignored_newline_follow_modifiers() {
    let (runtime, mut ctx) = context();
    assert_eq!(run("a~2%~&b~~", &[], &mut ctx, &runtime), "a\n\nb~");
    assert_eq!(run("a~:\n  b", &[], &mut ctx, &runtime), "a  b");
    assert_eq!(run("a~@\n  b", &[], &mut ctx, &runtime), "a\nb");
}

#[test] // CLHS 22.3.1.1
fn wrong_character_arguments_keep_the_directive_location() {
    let (runtime, mut ctx) = context();
    let value = string(&runtime, &mut ctx, "not a character");
    let parsed = parse("pre~C").expect("control");
    let mut sink = StringSink::new();
    let error = execute(&parsed, &[value], &mut ctx, &runtime, &mut sink)
        .expect_err("character type check");
    assert_eq!(error.position, 3);
    assert_eq!(error.directive, Some('C'));
    assert_eq!(error.kind, FormatErrorKind::WrongArgumentType);
}

#[test] // CLHS 22.3.1.1
fn character_directive_rejects_parameters_and_non_scalar_values() {
    let (runtime, mut ctx) = context();
    for (control, argument, expected) in [
        (
            "~1C",
            Word::character(u32::from('x')),
            FormatErrorKind::InvalidParameter,
        ),
        (
            "~C",
            Word::character(0xd800),
            FormatErrorKind::WrongArgumentType,
        ),
    ] {
        let parsed = parse(control).expect("control");
        let mut sink = StringSink::new();
        let error = execute(&parsed, &[argument], &mut ctx, &runtime, &mut sink)
            .expect_err("invalid character directive input");
        assert_eq!(error.kind, expected, "{control}");
    }
}

#[test] // CLHS 22.3.4.3
fn write_directive_uses_ambient_printer_specials() {
    let (runtime, mut ctx) = context();
    let value = string(&runtime, &mut ctx, "x");
    set_print_special(&mut ctx, &runtime, "*PRINT-ESCAPE*", Word::NIL);
    set_print_special(&mut ctx, &runtime, "*PRINT-BASE*", Word::fixnum(16));

    assert_eq!(
        run("~W|~W", &[value, Word::fixnum(31)], &mut ctx, &runtime),
        "x|1F"
    );
}

#[test] // CLHS 22.3.4.3
fn colon_write_directive_enables_pretty_printing() {
    let (runtime, mut ctx) = context();
    set_print_special(&mut ctx, &runtime, "*PRINT-PRETTY*", Word::NIL);
    set_print_special(&mut ctx, &runtime, "*PRINT-BASE*", Word::fixnum(16));
    let text = "x".repeat(80);
    let text_value = string(&runtime, &mut ctx, &text);
    let list = make_cons(&mut ctx, &runtime, Word::fixnum(31), Word::NIL).expect("tail");
    let list = make_cons(&mut ctx, &runtime, text_value, list).expect("list");

    assert_eq!(
        run("~:W", &[list], &mut ctx, &runtime),
        format!("(\"{text}\"\n 1F)")
    );
}

#[test] // CLHS 22.3.4.3
fn at_sign_write_directive_clears_level_and_length_limits() {
    let (runtime, mut ctx) = context();
    set_print_special(&mut ctx, &runtime, "*PRINT-LEVEL*", Word::fixnum(1));
    set_print_special(&mut ctx, &runtime, "*PRINT-LENGTH*", Word::fixnum(1));
    set_print_special(&mut ctx, &runtime, "*PRINT-BASE*", Word::fixnum(16));
    let inner_tail = make_cons(&mut ctx, &runtime, Word::fixnum(32), Word::NIL).expect("tail");
    let inner = make_cons(&mut ctx, &runtime, Word::fixnum(31), inner_tail).expect("inner");
    let outer_tail = make_cons(&mut ctx, &runtime, Word::fixnum(34), Word::NIL).expect("tail");
    let outer_tail = make_cons(&mut ctx, &runtime, Word::fixnum(33), outer_tail).expect("tail");
    let outer = make_cons(&mut ctx, &runtime, inner, outer_tail).expect("outer");

    assert_eq!(
        run("~W|~@W", &[outer, outer], &mut ctx, &runtime),
        "(# ...)|((1F 20) 21 22)"
    );
}

#[test] // CLHS 22.3.4.1
fn aesthetic_directive_uses_colon_nil_and_field_padding_rules() {
    let (runtime, mut ctx) = context();
    let value = string(&runtime, &mut ctx, "x");
    assert_eq!(run("~:A", &[Word::NIL], &mut ctx, &runtime), "()");
    assert_eq!(run("~5,2,1,'-A", &[value], &mut ctx, &runtime), "x-----");
    assert_eq!(run("~5,2,1,'-@A", &[value], &mut ctx, &runtime), "-----x");
    assert_eq!(run("~2,3,5,'-A", &[value], &mut ctx, &runtime), "x-----");
}

#[test] // CLHS 22.3.4.1/.3
fn aesthetic_and_write_directives_reject_invalid_parameters() {
    let (runtime, mut ctx) = context();
    let value = string(&runtime, &mut ctx, "x");
    for (control, arguments) in [
        ("~0,0A", vec![value]),
        ("~1,1,0,3A", vec![value]),
        ("~1W", vec![value]),
    ] {
        let parsed = parse(control).expect("control");
        let mut sink = StringSink::new();
        let error = execute(&parsed, &arguments, &mut ctx, &runtime, &mut sink)
            .expect_err("invalid field or printer parameter");
        assert_eq!(error.kind, FormatErrorKind::InvalidParameter, "{control}");
    }
}

#[test] // CLHS 22.3.8.3, 22.3.1.2
fn plural_and_line_directives_report_invalid_state_and_parameter_values() {
    let (runtime, mut ctx) = context();
    for (control, arguments, expected) in [
        ("~:P", vec![], FormatErrorKind::MissingArgument),
        (
            "~1P",
            vec![Word::fixnum(2)],
            FormatErrorKind::InvalidParameter,
        ),
        ("~-1%", vec![], FormatErrorKind::InvalidParameter),
        ("~'x%", vec![], FormatErrorKind::InvalidParameter),
        (
            "~v%",
            vec![string(&runtime, &mut ctx, "not a count")],
            FormatErrorKind::WrongArgumentType,
        ),
    ] {
        let parsed = parse(control).expect("control");
        let mut sink = StringSink::new();
        let error = execute(&parsed, &arguments, &mut ctx, &runtime, &mut sink)
            .expect_err("invalid plural or line directive input");
        assert_eq!(error.kind, expected, "{control}");
    }
}

#[test] // CLHS 22.3.1.1/.4/.5
fn form_feed_repeated_tildes_and_unknown_named_characters_are_emitted() {
    let (runtime, mut ctx) = context();
    let character = Word::character(u32::from('x'));
    assert_eq!(
        run(
            "~2|~3~|~:C|~@C",
            &[character, character],
            &mut ctx,
            &runtime
        ),
        "\u{c}\u{c}~~~|x|#\\x"
    );
    assert_eq!(run("~0%~0|~0~x", &[], &mut ctx, &runtime), "x");
    assert_eq!(run("a~3&b", &[], &mut ctx, &runtime), "a\n\n\nb");
    assert_eq!(run("a~0&b", &[], &mut ctx, &runtime), "ab");
}

#[test] // CLHS 22.3.1.1
fn the_colon_modifier_names_every_character_that_is_not_graphic() {
    let (runtime, mut ctx) = context();
    for character in '\0'..='\u{ff}' {
        let expected = if character.is_control() || character == ' ' {
            ncl_object::char_name(character)
                .unwrap_or("no name")
                .to_owned()
        } else {
            character.to_string()
        };
        let argument = Word::character(u32::from(character));
        assert_eq!(
            run("~:C", &[argument], &mut ctx, &runtime),
            expected,
            "{character:?}"
        );
    }
}

#[test] // CLHS 22.3.1.1
fn the_at_modifier_writes_what_the_reader_reads() {
    let (runtime, mut ctx) = context();
    for (character, expected) in [
        ('\0', "#\\Nul"),
        ('\u{0001}', "#\\Soh"),
        ('\u{001b}', "#\\Esc"),
        ('\u{0085}', "#\\Next-Line"),
        ('!', "#\\!"),
    ] {
        let argument = Word::character(u32::from(character));
        assert_eq!(
            run("~@C", &[argument], &mut ctx, &runtime),
            expected,
            "{character:?}"
        );
    }
}
