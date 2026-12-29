//! Lists that iteration consumes, limits on idle bodies, and `~/name/` names.

#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect to keep fixture failures local."
)]

use ncl_conditions::{ConditionIdentifier, condition_class_of};
use ncl_lib_format::{FormatErrorKind, execute, parse, register};
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, Instance, LambdaList,
    MultipleValues, ObjectError, Parameter, ParameterType, Runtime, ThreadContext, Word, make_cons,
    make_string, rplacd, slot_ref, string_length, string_ref, symbol_name,
};
use ncl_printer::StringSink;

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("context");
    ncl_conditions::register(&runtime, &mut ctx).expect("conditions");
    ncl_lib_streams::register(&runtime, &mut ctx).expect("streams");
    register(&runtime, &mut ctx).expect("format");
    (runtime, ctx)
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> HeapRootedWord {
    let word = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>()).expect("string");
    HeapRootedWord::new(ctx, word).expect("root string")
}

fn cons(runtime: &Runtime, ctx: &mut ThreadContext, car: Word, cdr: Word) -> HeapRootedWord {
    let word = make_cons(ctx, runtime, car, cdr).expect("cons");
    HeapRootedWord::new(ctx, word).expect("root cons")
}

fn text(ctx: &ThreadContext, value: Word) -> String {
    (0..string_length(ctx, value).expect("length"))
        .map(|index| string_ref(ctx, value, index).expect("character"))
        .collect()
}

fn assert_list_type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    control: &str,
    argument: &HeapRootedWord,
    datum: &HeapRootedWord,
) {
    let format = runtime
        .function(ctx, "COMMON-LISP", "FORMAT")
        .and_then(|word| FunctionObject::try_from(word).ok())
        .expect("FORMAT");
    let control_word = string(runtime, ctx, control);
    assert_eq!(
        runtime.call_builtin(
            ctx,
            format,
            &[Word::NIL, control_word.get(), argument.get()],
        ),
        Err(ObjectError::TypeError),
        "{control}"
    );
    let condition = ctx.take_pending_condition().expect("condition");
    let condition = HeapRootedWord::new(ctx, condition).expect("root condition");
    let class = condition_class_of(ctx, condition.get()).expect("condition class");
    let expected = ConditionIdentifier::TypeError
        .class(ctx, runtime)
        .expect("TYPE-ERROR class");
    assert_eq!(class.as_word(), expected.as_word(), "{control}");
    let instance = Instance::from_word(condition.get());
    assert_eq!(
        slot_ref(ctx, instance, 0).expect("datum"),
        datum.get(),
        "{control}"
    );
    let expected_type = slot_ref(ctx, instance, 1).expect("expected type");
    let name = symbol_name(ctx, expected_type).expect("type name");
    assert_eq!(text(ctx, name), "LIST", "{control}");
}

#[test] // CLHS 22.3.7.4: ~{ takes a list, and ~:{ takes a list of sublists.
fn iteration_reports_the_value_that_is_not_a_list() {
    let (runtime, mut ctx) = context();
    let atom = string(&runtime, &mut ctx, "foo");
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1)).expect("root one");
    let dotted = cons(&runtime, &mut ctx, Word::NIL, atom.get());
    let atoms = cons(&runtime, &mut ctx, atom.get(), Word::NIL);
    let dotted_rows = cons(&runtime, &mut ctx, dotted.get(), Word::NIL);
    for (control, argument, datum) in [
        ("~{~A~}", &one, &one),
        ("~{~A~}", &atom, &atom),
        ("~{~A~}", &dotted, &atom),
        ("~:{~A~}", &atom, &atom),
        ("~:{~A~}", &dotted, &atom),
        ("~:{~A~}", &atoms, &atom),
        ("~:{~A~}", &dotted_rows, &atom),
        ("~:@{~A~}", &one, &one),
        ("~:@{~A~}", &dotted, &atom),
    ] {
        assert_list_type_error(&runtime, &mut ctx, control, argument, datum);
    }
}

#[test] // CLHS 22.3.7.4: a circular list has no end to iterate to.
fn iteration_rejects_a_circular_list() {
    let (runtime, mut ctx) = context();
    let circular = cons(&runtime, &mut ctx, Word::fixnum(1), Word::NIL);
    rplacd(&mut ctx, circular.get(), circular.get()).expect("make cycle");
    let control = parse("~{~A~}").expect("control");
    let mut sink = StringSink::new();
    let error = execute(&control, &[circular.get()], &mut ctx, &runtime, &mut sink)
        .expect_err("circular list");
    assert_eq!(error.kind, FormatErrorKind::ImproperList);
}

#[test] // CLHS 22.3.7.4: the prefix parameter bounds a body that consumes nothing.
fn a_limit_bounds_a_body_that_consumes_no_argument() {
    let (runtime, mut ctx) = context();
    let values = cons(&runtime, &mut ctx, Word::fixnum(1), Word::NIL);
    for (control, argument, expected) in [
        ("~1{x~}", values.get(), "x"),
        ("~3{x~}", values.get(), "xxx"),
        ("~1@{x~}", Word::fixnum(1), "x"),
        ("~3@{x~}", Word::fixnum(1), "xxx"),
    ] {
        let parsed = parse(control).expect("control");
        let mut sink = StringSink::new();
        execute(&parsed, &[argument], &mut ctx, &runtime, &mut sink).expect("bounded iteration");
        assert_eq!(sink.into_string(), expected, "{control}");
    }
}

const PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("VALUE"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("COLON"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("AT-SIGN"),
        ty: ParameterType::Any,
    },
];

fn write_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let write_string = runtime
        .function(ctx, "COMMON-LISP", "WRITE-STRING")
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    let call = [arguments.required(1)?, arguments.required(0)?];
    runtime.call_builtin(ctx, write_string, &call)
}

#[test] // CLHS 22.3.5.4: the name splits at its first colon, whatever the symbol's status.
fn a_function_name_splits_at_its_first_colon() {
    let (runtime, mut ctx) = context();
    for name in ["PLAIN", "WITH:COLONS::INSIDE:NAME"] {
        let descriptor = Builtin {
            lambda_list: LambdaList::fixed(PARAMETERS),
            convention: BuiltinConvention::Direct(Arity::exact(4)),
        };
        runtime
            .register_builtin(
                &mut ctx,
                BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new(name)),
                BuiltinImplementation::direct(descriptor, write_value),
            )
            .expect("register function");
    }
    let value = string(&runtime, &mut ctx, "x");
    for control in [
        "~/ncl-test:plain/",
        "~/ncl-test::plain/",
        "~/ncl-test:with:colons::inside:name/",
        "~/ncl-test::with:colons::inside:name/",
    ] {
        let parsed = parse(control).expect("control");
        let mut sink = StringSink::new();
        execute(&parsed, &[value.get()], &mut ctx, &runtime, &mut sink).expect("named function");
        assert_eq!(sink.into_string(), "x", "{control}");
    }
}
