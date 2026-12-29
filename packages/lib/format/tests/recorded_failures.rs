//! FORMAT failures on the stream of a logical block.

#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect to keep fixture failures local."
)]

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues,
    ObjectError, Package, Parameter, ParameterType, Runtime, RustBuiltin, ThreadContext, Word,
    make_string, set_symbol_value,
};

const ONE: &[Parameter] = &[Parameter {
    name: BuiltinName::new("STREAM"),
    ty: ParameterType::Any,
}];
const TWO: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("STRING"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
];

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name): (&str, &str),
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, arguments)
}

fn format_to(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    control: &str,
) -> Result<Word, ObjectError> {
    let stream = HeapRootedWord::new(ctx, stream)?;
    let control: Vec<char> = control.chars().collect();
    let control = make_string(ctx, runtime, &control)?;
    let arguments = [stream.get(), control];
    call(runtime, ctx, ("COMMON-LISP", "FORMAT"), &arguments)
}

fn text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    format_to(ctx, runtime, args.required(0)?, "text")
}

fn missing_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    format_to(ctx, runtime, args.required(0)?, "~A")
}

const fn failing_write(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::ControlError)
}

fn define(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name): (BuiltinPackage, &'static str),
    (parameters, arity): (&'static [Parameter], u8),
    function: RustBuiltin,
) {
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(parameters),
        convention: BuiltinConvention::Direct(Arity::exact(arity)),
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(package, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, function),
        )
        .expect("register");
}

/// Run `body` in a logical block that has no prefix or suffix, then call
/// `%PPRINT-POP`, which is an error when no block is left.
fn run_in_block(body: RustBuiltin, writes_fail: bool) -> [Result<Word, ObjectError>; 2] {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("context");
    ncl_conditions::register(&runtime, &mut ctx).expect("conditions");
    ncl_lib_streams::register(&runtime, &mut ctx).expect("streams");
    ncl_printer::register(&mut ctx, &runtime).expect("printer");
    ncl_lib_format::register(&runtime, &mut ctx).expect("format");
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .expect("COMMON-LISP");
    let (pretty, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "*PRINT-PRETTY*")
        .expect("symbol");
    set_symbol_value(&mut ctx, pretty, Word::TRUE).expect("value");
    let identifier = (BuiltinPackage::NclTest, "BODY");
    define(&runtime, &mut ctx, identifier, (ONE, 1), body);
    if writes_fail {
        let identifier = (BuiltinPackage::CommonLisp, "WRITE-STRING");
        define(&runtime, &mut ctx, identifier, (TWO, 2), failing_write);
    }
    let make_stream = ("COMMON-LISP", "MAKE-STRING-OUTPUT-STREAM");
    let stream = call(&runtime, &mut ctx, make_stream, &[]).expect("stream");
    let stream = HeapRootedWord::new(&ctx, stream).expect("root");
    let empty = make_string(&mut ctx, &runtime, &[]).expect("string");
    let body = runtime
        .function(&mut ctx, "NCL-TEST", "BODY")
        .expect("body");
    let arguments = [stream.get(), Word::NIL, empty, Word::NIL, empty, body];
    let block = ("NCL-EXT", "%PPRINT-LOGICAL-BLOCK");
    let result = call(&runtime, &mut ctx, block, &arguments);
    let pop = call(&runtime, &mut ctx, ("NCL-EXT", "%PPRINT-POP"), &[]);
    [result, pop]
}

#[test] // CLHS 22.3.5: FORMAT can write to the stream of PPRINT-LOGICAL-BLOCK.
fn a_failed_format_ends_the_enclosing_block() {
    let no_block = Err(ObjectError::ControlError);
    for (body, writes_fail, expected) in [
        (text as RustBuiltin, false, Ok(Word::NIL)),
        (missing_argument, false, Err(ObjectError::TypeError)),
        (text, true, Err(ObjectError::ControlError)),
    ] {
        assert_eq!(run_in_block(body, writes_fail), [expected, no_block]);
    }
}
