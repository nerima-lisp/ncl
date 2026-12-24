//! Failures injected into macro registration and the environment macro expanders.

use ncl_lib_macros::{list, register, symbol};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Runtime, StorageCondition, ThreadContext, Word,
    make_cons,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; registration is the longest at a few allocations per builtin.
const ALLOCATION_LIMIT: usize = 8192;

/// An object to build and pass to a builtin.
#[derive(Clone, Copy, Debug)]
enum Object<'a> {
    Nil,
    Fixnum(i64),
    Symbol(&'a str),
    List(&'a [Self]),
    Dotted(&'a Self, &'a Self),
}

use Object::{Dotted, Fixnum, List, Nil, Symbol};

fn unregistered() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

fn registered() -> Result<(Runtime, ThreadContext), ObjectError> {
    let (runtime, ctx) = unregistered()?;
    register(&runtime)?;
    Ok((runtime, ctx))
}

fn build(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: &Object<'_>,
) -> Result<HeapRootedWord, ObjectError> {
    let word = match object {
        Nil => Word::NIL,
        Fixnum(value) => Word::fixnum(*value),
        Symbol(name) => symbol(ctx, runtime, name)?,
        List(items) => {
            let items = items
                .iter()
                .map(|item| build(runtime, ctx, item))
                .collect::<Result<Vec<_>, _>>()?;
            let words = items.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
            list(ctx, runtime, &words)?
        }
        Dotted(head, tail) => {
            let head = build(runtime, ctx, head)?;
            let tail = build(runtime, ctx, tail)?;
            make_cons(ctx, runtime, head.get(), tail.get())?
        }
    };
    HeapRootedWord::new(ctx, word)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    runtime.call_builtin(ctx, function, arguments)
}

/// Call the macro function of `name` with `form` and the null environment.
fn expand(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    form: &HeapRootedWord,
) -> Result<Word, ObjectError> {
    call(runtime, ctx, name, &[form.get(), Word::NIL])
}

/// Fail each allocation of `attempt` in turn and return how many there were.
///
/// Every step takes a fresh runtime from `setup`. An attempt interns symbols, so reusing one
/// runtime would shift the later allocations and skip some of them.
fn sweep(
    label: &str,
    setup: impl Fn() -> Result<(Runtime, ThreadContext), ObjectError>,
    prepare: impl Fn(&Runtime, &mut ThreadContext) -> Result<HeapRootedWord, ObjectError>,
    attempt: impl Fn(&Runtime, &mut ThreadContext, &HeapRootedWord) -> Result<(), ObjectError>,
) -> Result<usize, ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = setup()?;
        let argument = prepare(&runtime, &mut ctx)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = attempt(&runtime, &mut ctx, &argument);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        match result {
            Ok(()) => return Ok(count),
            Err(error) => assert_eq!(error, EXHAUSTED, "{label} at allocation {count}"),
        }
    }
    panic!("{label} never succeeded");
}

#[test]
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let allocations = sweep(
        "registration",
        unregistered,
        |_, ctx| HeapRootedWord::new(ctx, Word::NIL),
        |runtime, _, _| register(runtime),
    )?;
    assert!(allocations > 0);
    Ok(())
}

#[test]
fn environment_macros_report_each_failed_allocation() -> Result<(), ObjectError> {
    let cases: [(&str, &[Object<'_>]); 10] = [
        ("LAMBDA", &[Nil, Fixnum(1)]),
        ("STEP", &[Symbol("FORM")]),
        ("TIME", &[Symbol("FORM")]),
        ("TRACE", &[]),
        ("TRACE", &[Symbol("F"), Symbol("G")]),
        ("UNTRACE", &[]),
        ("UNTRACE", &[Symbol("F"), Symbol("G")]),
        ("WITH-COMPILATION-UNIT", &[Nil, Fixnum(1)]),
        (
            "WITH-COMPILATION-UNIT",
            &[List(&[Symbol("KEYWORD::OVERRIDE"), Fixnum(1)]), Fixnum(2)],
        ),
        (
            "WITH-CONDITION-RESTARTS",
            &[Symbol("C"), Symbol("R"), Fixnum(1)],
        ),
    ];
    for (name, operands) in cases {
        let allocations = sweep(
            name,
            registered,
            |runtime, ctx| {
                let operands = build(runtime, ctx, &List(operands))?;
                let operator = symbol(ctx, runtime, name)?;
                let form = make_cons(ctx, runtime, operator, operands.get())?;
                HeapRootedWord::new(ctx, form)
            },
            |runtime, ctx, form| expand(runtime, ctx, name, form).map(drop),
        )?;
        assert!(allocations > 0, "{name} {operands:?} allocates nothing");
    }
    Ok(())
}

#[test]
fn malformed_macro_calls_are_refused() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let cases = [
        ("STEP", List(&[Symbol("STEP")])),
        ("STEP", List(&[Symbol("STEP"), Fixnum(1), Fixnum(2)])),
        ("TIME", List(&[Symbol("TIME")])),
        ("TIME", List(&[Symbol("TIME"), Fixnum(1), Fixnum(2)])),
        (
            "WITH-COMPILATION-UNIT",
            List(&[Symbol("WITH-COMPILATION-UNIT")]),
        ),
        (
            "WITH-COMPILATION-UNIT",
            List(&[Symbol("WITH-COMPILATION-UNIT"), Fixnum(3)]),
        ),
        (
            "WITH-COMPILATION-UNIT",
            List(&[
                Symbol("WITH-COMPILATION-UNIT"),
                Dotted(&Fixnum(3), &Fixnum(4)),
            ]),
        ),
        (
            "WITH-CONDITION-RESTARTS",
            List(&[Symbol("WITH-CONDITION-RESTARTS"), Fixnum(1)]),
        ),
    ];
    for (name, form) in cases {
        let form = build(&runtime, &mut ctx, &form)?;
        assert_eq!(
            expand(&runtime, &mut ctx, name, &form),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
    for name in [
        "LAMBDA",
        "STEP",
        "TIME",
        "TRACE",
        "UNTRACE",
        "WITH-COMPILATION-UNIT",
        "WITH-CONDITION-RESTARTS",
        "SETF",
    ] {
        for form in [Fixnum(3), Nil] {
            let form = build(&runtime, &mut ctx, &form)?;
            assert_eq!(
                expand(&runtime, &mut ctx, name, &form),
                Err(ObjectError::TypeError),
                "{name}"
            );
        }
    }
    Ok(())
}

#[test]
fn function_builtins_refuse_malformed_arguments() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    for (name, argument) in [
        ("PROCLAIM", Nil),
        ("PROCLAIM", Fixnum(3)),
        ("PROCLAIM", List(&[Fixnum(3)])),
        ("PROCLAIM", List(&[Symbol("SPECIAL"), Fixnum(3)])),
        ("VALUES-LIST", Fixnum(3)),
        ("VALUES-LIST", Dotted(&Fixnum(1), &Fixnum(2))),
        ("FUNCTION-LAMBDA-EXPRESSION", Fixnum(3)),
    ] {
        let argument = build(&runtime, &mut ctx, &argument)?;
        let result = call(&runtime, &mut ctx, name, &[argument.get()]);
        assert!(result.is_err(), "{name}: {result:?}");
        let _ = ctx.take_pending_lisp_error();
    }
    Ok(())
}
