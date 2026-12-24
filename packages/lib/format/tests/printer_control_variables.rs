//! FORMAT directives under non-default printer control variables and field widths.

#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect and unwrap to keep fixture failures local."
)]

use ncl_lib_format::{FormatErrorKind, execute, parse};
use ncl_object::{
    HeapRootedWord, Package, Runtime, ThreadContext, Word, make_cons, make_instance, make_string,
    rplacd, set_symbol_special, set_symbol_value,
};
use ncl_printer::StringSink;

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("register context");
    (runtime, ctx)
}

fn run(control: &str, arguments: &[Word], ctx: &mut ThreadContext, runtime: &Runtime) -> String {
    let parsed = parse(control).expect("control");
    let mut sink = StringSink::new();
    execute(&parsed, arguments, ctx, runtime, &mut sink).expect("execute");
    sink.into_string()
}

fn set_special(ctx: &mut ThreadContext, runtime: &Runtime, name: &str, value: Word) {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .expect("COMMON-LISP package");
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .expect("print special");
    set_symbol_special(ctx, symbol, true).expect("mark print special");
    set_symbol_value(ctx, symbol, value).expect("set print special");
}

#[test] // CLHS 22.3.4: ~A and ~S honour the printer control variables
fn value_directives_use_the_current_print_base() {
    let (runtime, mut ctx) = context();
    set_special(&mut ctx, &runtime, "*PRINT-BASE*", Word::fixnum(2));
    let five = Word::fixnum(5);
    assert_eq!(run("~A ~S", &[five, five], &mut ctx, &runtime), "101 101");
    assert_eq!(run("~D ~X", &[five, five], &mut ctx, &runtime), "5 5");
}

#[test] // CLHS 22.3.4.2: ~S does not force *print-readably*
fn standard_directive_prints_unreadable_objects_by_default() {
    let (runtime, mut ctx) = context();
    let instance = make_instance(&mut ctx, &runtime, Word::NIL, &[])
        .map(Into::into)
        .expect("instance");
    assert!(run("~S", &[instance], &mut ctx, &runtime).starts_with("#<"));
}

#[test] // CLHS 22.3.2: a non-integer prints in ~A format with decimal base
fn integer_and_float_fallbacks_print_decimal() {
    let (runtime, mut ctx) = context();
    set_special(&mut ctx, &runtime, "*PRINT-BASE*", Word::fixnum(2));
    let five = make_cons(&mut ctx, &runtime, Word::fixnum(5), Word::NIL).expect("cons");
    assert_eq!(run("~X", &[five], &mut ctx, &runtime), "(5)");
    let text = make_string(&mut ctx, &runtime, &['a']).expect("string");
    assert_eq!(run("~3F|~F", &[text, text], &mut ctx, &runtime), "a  |a");
}

#[test] // CLHS 22.3.4: padding grows by colinc from the printed width
fn field_width_steps_by_colinc_and_ignores_negative_widths() {
    let (runtime, mut ctx) = context();
    let value = make_string(&mut ctx, &runtime, &['N', 'I', 'L']).expect("string");
    for (control, expected) in [
        ("~4,3A|", "NIL   |"),
        ("~7,3@A|", "      NIL|"),
        ("~3,,-1A|", "NIL|"),
        ("~2,,-1A|", "NIL|"),
        ("~-100A|", "NIL|"),
        ("~-100000000000000000000A|", "NIL|"),
    ] {
        assert_eq!(
            run(control, &[value], &mut ctx, &runtime),
            expected,
            "{control}"
        );
    }
    let number = Word::fixnum(1234);
    assert_eq!(run("~-1D", &[number], &mut ctx, &runtime), "1234");
}

#[test] // CLHS 22.4 *PRINT-CIRCLE*: every element that a logical block prints can have a label
fn a_block_labels_the_elements_after_the_print_length() {
    let (runtime, mut ctx) = context();
    let part = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).expect("cons");
    let part = HeapRootedWord::new(&ctx, part).expect("root");
    let two = HeapRootedWord::new(&ctx, Word::fixnum(2)).expect("root");
    let shared = HeapRootedWord::new(&ctx, Word::NIL).expect("root");
    for element in [&part, &two, &part] {
        let cell = make_cons(&mut ctx, &runtime, element.get(), shared.get()).expect("cons");
        shared.set(cell);
    }
    let last = make_cons(&mut ctx, &runtime, Word::fixnum(2), Word::NIL).expect("cons");
    let last = HeapRootedWord::new(&ctx, last).expect("root");
    let cycle = make_cons(&mut ctx, &runtime, Word::fixnum(1), last.get()).expect("cons");
    let cycle = HeapRootedWord::new(&ctx, cycle).expect("root");
    rplacd(&mut ctx, last.get(), cycle.get()).expect("rplacd");
    set_special(&mut ctx, &runtime, "*PRINT-CIRCLE*", Word::TRUE);
    set_special(&mut ctx, &runtime, "*PRINT-LENGTH*", Word::fixnum(1));
    for (control, object, expected) in [
        ("~:<~A ~A ~A~:>", &shared, "(#1=(1) 2 #1#)"),
        ("~:<~@{~A~^ ~}~:>", &cycle, "#1=(1 2 . #1#)"),
    ] {
        assert_eq!(run(control, &[object.get()], &mut ctx, &runtime), expected);
    }
}

#[test] // CLHS 22.3.8.3: ~:P is ~:* followed by ~P
fn colon_plural_keeps_the_argument_position() {
    let (runtime, mut ctx) = context();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    assert_eq!(run("~D~:P,~D~:P", &[one, two], &mut ctx, &runtime), "1,2s");
    let list = make_cons(&mut ctx, &runtime, one, Word::NIL).expect("cons");
    assert_eq!(run("~{~D~}~:P", &[list], &mut ctx, &runtime), "1s");
}

#[test] // CLHS 22.3.9.2: omitted and NIL parameters do not count
fn up_arrow_compares_only_the_supplied_parameters() {
    let (runtime, mut ctx) = context();
    let character = Word::character(u32::from('x'));
    for (control, arguments, expected) in [
        ("a~v^b", vec![Word::NIL], "a"),
        ("a~v^b", vec![Word::NIL, Word::NIL], "ab"),
        ("a~1,1,v^b", vec![Word::NIL], "a"),
        ("a~'x^b", vec![], "ab"),
        ("a~v,'x^b", vec![character], "a"),
        ("a~1,2,3^b", vec![], "a"),
        ("~:{~0:^~A~}|", vec![], "|"),
    ] {
        let mut arguments = arguments;
        if control.starts_with("~:{") {
            let one = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).expect("cons");
            let two = make_cons(&mut ctx, &runtime, one, Word::NIL).expect("cons");
            let all = make_cons(&mut ctx, &runtime, one, two).expect("cons");
            arguments.push(all);
        }
        assert_eq!(
            run(control, &arguments, &mut ctx, &runtime),
            expected,
            "{control}"
        );
    }
}

#[test] // CLHS 22.3.7.4: an empty body takes the control string from the arguments
fn empty_iteration_body_uses_a_control_argument() {
    let (runtime, mut ctx) = context();
    let control = make_string(&mut ctx, &runtime, &['<', '~', 'A', '>']).expect("control");
    let list = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).expect("cons");
    assert_eq!(run("~{~}", &[control, list], &mut ctx, &runtime), "<1>");

    let parsed = parse("~{~}").expect("control");
    let mut sink = StringSink::new();
    let error = execute(&parsed, &[Word::NIL, list], &mut ctx, &runtime, &mut sink)
        .expect_err("the control argument must be a string");
    assert_eq!(error.kind, FormatErrorKind::WrongArgumentType);
    let broken = make_string(&mut ctx, &runtime, &['~']).expect("control");
    let error = execute(&parsed, &[broken, list], &mut ctx, &runtime, &mut sink)
        .expect_err("the control argument must parse");
    assert!(matches!(error.kind, FormatErrorKind::Parse(_)));
}
