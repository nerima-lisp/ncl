//! Tests for the registered PARSE-INTEGER and SET-SYNTAX-FROM-CHAR builtins.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin behavior.")]

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    FunctionObject, LispError, ObjectError, Runtime, ThreadContext, Word, make_string, push_root,
    string_ref, symbol_name, symbol_value,
};
use ncl_reader::{ReadOptions, Readtable, read_from_string};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_reader::register(&runtime).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function).unwrap(), args)
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    let characters = text.chars().collect::<Vec<_>>();
    make_string(ctx, runtime, &characters).unwrap()
}

#[test]
fn parse_integer_returns_the_integer_and_signals_parse_error_on_junk() {
    let (runtime, mut ctx) = setup();

    let text = string(&runtime, &mut ctx, " -123 ");
    assert_eq!(
        call(&runtime, &mut ctx, "PARSE-INTEGER", &[text]),
        Ok(Word::fixnum(-123))
    );

    let junk = string(&runtime, &mut ctx, "12a");
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "PARSE-INTEGER")
        .unwrap();
    let function = FunctionObject::try_from(function).unwrap();
    assert!(
        runtime
            .call_builtin_from_generated_code(&mut ctx, function, &[junk])
            .is_err()
    );
    assert_eq!(
        ctx.take_pending_lisp_error(),
        Some(LispError::Condition(ConditionErrorData::ParseError))
    );
}

#[test]
fn set_syntax_from_char_changes_the_current_readtable() {
    let (runtime, mut ctx) = setup();

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "SET-SYNTAX-FROM-CHAR",
            &[
                Word::character(u32::from('a')),
                Word::character(u32::from(' ')),
            ],
        ),
        Ok(Word::TRUE)
    );

    let mut package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let _package_root = push_root(&mut ctx, &mut package);
    let (variable, _) = ncl_object::Package::from_word(package)
        .intern(&mut ctx, &runtime, "*READTABLE*")
        .unwrap();
    let table = symbol_value(&ctx, variable).unwrap();
    let mut options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    options.set_readtable(Readtable::from_object(
        ncl_readtables::Readtable::from_word(table),
    ));
    let symbol = read_from_string(&mut ctx, &runtime, "axa", &options)
        .unwrap()
        .unwrap();
    let name = symbol_name(&ctx, symbol).unwrap();
    assert_eq!(string_ref(&ctx, name, 0), Ok('X'));
    assert_eq!(ncl_object::string_length(&ctx, name), Ok(1));
}
