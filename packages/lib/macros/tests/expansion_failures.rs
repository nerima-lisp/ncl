//! Failures injected into macro registration and the environment macro expanders.

use ncl_lib_macros::{list, register, symbol};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Runtime, StorageCondition, ThreadContext, Word,
    car, cdr, make_cons, make_string, set_symbol_plist,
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
    let (runtime, mut ctx) = unregistered()?;
    register(&runtime, &mut ctx)?;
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

/// Fail each allocation of the expansion of `(name operand...)` in turn.
fn sweep_expansions(cases: &[(&str, &[Object<'_>])]) -> Result<(), ObjectError> {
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
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let allocations = sweep(
        "registration",
        unregistered,
        |_, ctx| HeapRootedWord::new(ctx, Word::NIL),
        |runtime, ctx, _| register(runtime, ctx),
    )?;
    assert!(allocations > 0);
    Ok(())
}

#[test]
fn environment_macros_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_expansions(&[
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
    ])
}

#[test]
fn hash_table_iterator_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_expansions(&[(
        "WITH-HASH-TABLE-ITERATOR",
        &[List(&[Symbol("NEXT"), Symbol("TABLE")]), Fixnum(1)],
    )])?;
    let malformed: [&[Object<'_>]; 4] = [
        &[],
        &[Fixnum(1)],
        &[List(&[Symbol("NEXT")])],
        &[List(&[Fixnum(1), Symbol("TABLE")])],
    ];
    let (runtime, mut ctx) = registered()?;
    for operands in malformed {
        let operands = build(&runtime, &mut ctx, &List(operands))?;
        let name = symbol(&mut ctx, &runtime, "WITH-HASH-TABLE-ITERATOR")?;
        let form = make_cons(&mut ctx, &runtime, name, operands.get())?;
        let form = HeapRootedWord::new(&ctx, form)?;
        let result = expand(&runtime, &mut ctx, "WITH-HASH-TABLE-ITERATOR", &form);
        assert_eq!(result, Err(ObjectError::TypeError), "{operands:?}");
    }
    Ok(())
}

#[test]
fn variable_definers_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_expansions(&[
        ("DEFVAR", &[Symbol("V"), Fixnum(1), Fixnum(2)]),
        ("DEFPARAMETER", &[Symbol("V"), Fixnum(1), Fixnum(2)]),
        ("DEFINE-SYMBOL-MACRO", &[Symbol("V"), Fixnum(1)]),
    ])
}

#[test]
fn get_rejects_a_non_symbol_and_a_malformed_property_list() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let name = build(&runtime, &mut ctx, &Symbol("P"))?;
    let odd = build(&runtime, &mut ctx, &List(&[Symbol("KEY")]))?;
    set_symbol_plist(&mut ctx, name.get(), odd.get())?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "GET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    for object in [Word::fixnum(1), name.get()] {
        let result = runtime.call_builtin(&mut ctx, function, &[object, Word::NIL]);
        assert_eq!(result, Err(ObjectError::TypeError), "{object:?}");
    }

    let environment = build(&runtime, &mut ctx, &List(&[Fixnum(5)]))?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "MACRO-FUNCTION")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let result = runtime.call_builtin(&mut ctx, function, &[name.get(), environment.get()]);
    assert_eq!(result, Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn package_macros_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_expansions(&[
        ("IN-PACKAGE", &[Symbol("P")]),
        (
            "DEFPACKAGE",
            &[
                Symbol("P"),
                List(&[Symbol("NICKNAMES"), Symbol("Q")]),
                List(&[Symbol("DOCUMENTATION"), Symbol("TEXT")]),
                List(&[Symbol("SIZE"), Fixnum(8)]),
                List(&[Symbol("SHADOW"), Symbol("A")]),
                List(&[
                    Symbol("SHADOWING-IMPORT-FROM"),
                    Symbol("SOURCE"),
                    Symbol("B"),
                ]),
                List(&[Symbol("USE"), Symbol("SOURCE")]),
                List(&[Symbol("INTERN"), Symbol("C")]),
                List(&[Symbol("IMPORT-FROM"), Symbol("SOURCE"), Symbol("D")]),
                List(&[Symbol("EXPORT"), Symbol("E")]),
            ],
        ),
    ])
}

#[test]
fn string_output_macro_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let declaration = List(&[Symbol("DECLARE"), List(&[Symbol("IGNORABLE"), Symbol("S")])]);
    sweep_expansions(&[
        (
            "WITH-OUTPUT-TO-STRING",
            &[List(&[Symbol("S")]), declaration, Fixnum(1)],
        ),
        (
            "WITH-OUTPUT-TO-STRING",
            &[
                List(&[
                    Symbol("S"),
                    Symbol("BUFFER"),
                    Symbol("KEYWORD::ELEMENT-TYPE"),
                    Symbol("KIND"),
                ]),
                declaration,
                Fixnum(1),
            ],
        ),
    ])
}

#[test]
fn malformed_package_macro_calls_are_refused() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let cases: [(&str, &[Object<'_>]); 12] = [
        ("IN-PACKAGE", &[]),
        ("IN-PACKAGE", &[Fixnum(3)]),
        ("DEFPACKAGE", &[]),
        ("DEFPACKAGE", &[Fixnum(3)]),
        ("DEFPACKAGE", &[Symbol("P"), Nil]),
        ("DEFPACKAGE", &[Symbol("P"), Fixnum(3)]),
        ("DEFPACKAGE", &[Symbol("P"), List(&[Fixnum(3)])]),
        (
            "DEFPACKAGE",
            &[Symbol("P"), List(&[Symbol("USE"), Fixnum(3)])],
        ),
        (
            "DEFPACKAGE",
            &[Symbol("P"), List(&[Symbol("SIZE"), Fixnum(1), Fixnum(2)])],
        ),
        ("DEFPACKAGE", &[Symbol("P"), List(&[Symbol("IMPORT-FROM")])]),
        (
            "DEFPACKAGE",
            &[Symbol("P"), List(&[Symbol("SHADOWING-IMPORT-FROM")])],
        ),
        (
            "DEFPACKAGE",
            &[
                Symbol("P"),
                List(&[Symbol("IMPORT-FROM"), Symbol("SOURCE"), Fixnum(3)]),
            ],
        ),
    ];
    for (name, operands) in cases {
        let operands = build(&runtime, &mut ctx, &List(operands))?;
        let operator = symbol(&mut ctx, &runtime, name)?;
        let form = make_cons(&mut ctx, &runtime, operator, operands.get())?;
        let form = HeapRootedWord::new(&ctx, form)?;
        assert_eq!(
            expand(&runtime, &mut ctx, name, &form),
            Err(ObjectError::TypeError),
            "{name}"
        );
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
        "IN-PACKAGE",
        "DEFPACKAGE",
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

/// `(operator operand*)` as an object to build.
fn form<'a>(
    items: &'a [Object<'a>],
) -> impl Fn(&Runtime, &mut ThreadContext) -> Result<HeapRootedWord, ObjectError> + 'a {
    move |runtime, ctx| build(runtime, ctx, &List(items))
}

fn operator<'a>(items: &[Object<'a>]) -> &'a str {
    match items.first() {
        Some(Symbol(name)) => name,
        _ => panic!("a macro form starts with its operator: {items:?}"),
    }
}

#[test]
fn condition_macros_report_each_failed_allocation() -> Result<(), ObjectError> {
    let x = Symbol("X");
    let report = List(&[Symbol("KEYWORD::REPORT"), Symbol("F")]);
    let restart = List(&[
        Symbol("R"),
        List(&[x]),
        Symbol("KEYWORD::INTERACTIVE"),
        Symbol("F"),
        Symbol("KEYWORD::TEST"),
        Symbol("G"),
        x,
    ]);
    let plain = List(&[Symbol("R"), Nil, Fixnum(1)]);
    let quoted = List(&[Symbol("QUOTE"), x]);
    let slot = List(&[
        x,
        Symbol("KEYWORD::INITARG"),
        Symbol("KEYWORD::X"),
        Symbol("KEYWORD::INITFORM"),
        Fixnum(1),
        Symbol("KEYWORD::READER"),
        Symbol("R"),
        Symbol("KEYWORD::ACCESSOR"),
        Symbol("A"),
    ]);
    let slots = List(&[slot, Symbol("Y")]);
    let defaults = List(&[
        Symbol("KEYWORD::DEFAULT-INITARGS"),
        Symbol("KEYWORD::X"),
        Fixnum(2),
    ]);
    let cases: &[&[Object<'_>]] = &[
        &[Symbol("CHECK-TYPE"), x, Symbol("INTEGER")],
        &[Symbol("CHECK-TYPE"), Fixnum(1), Symbol("INTEGER")],
        &[Symbol("CHECK-TYPE"), Nil, Symbol("NULL")],
        &[Symbol("CHECK-TYPE"), quoted, Symbol("SYMBOL")],
        &[
            Symbol("CHECK-TYPE"),
            List(&[Symbol("CAR"), x]),
            Symbol("INTEGER"),
        ],
        &[Symbol("ASSERT"), x],
        &[Symbol("ASSERT"), x, Nil, Symbol("F"), Fixnum(1)],
        &[
            Symbol("WITH-SIMPLE-RESTART"),
            List(&[Symbol("R"), Symbol("F")]),
        ],
        &[
            Symbol("WITH-SIMPLE-RESTART"),
            List(&[Symbol("R"), Symbol("F"), x]),
            x,
            x,
        ],
        &[Symbol("WITH-SIMPLE-RESTART"), List(&[Symbol("R")]), x],
        &[Symbol("RESTART-CASE"), x, restart, plain],
        &[
            Symbol("RESTART-CASE"),
            List(&[Symbol("F"), x]),
            List(&[Symbol("R"), Nil, report]),
        ],
        &[Symbol("RESTART-CASE"), List(&[Symbol("SIGNAL"), x]), plain],
        &[
            Symbol("RESTART-CASE"),
            List(&[Symbol("ERROR"), x, x]),
            plain,
        ],
        &[Symbol("RESTART-CASE"), List(&[Symbol("WARN"), x]), plain],
        &[
            Symbol("RESTART-CASE"),
            List(&[Symbol("CERROR"), x, x, x]),
            plain,
        ],
        &[Symbol("RESTART-CASE"), List(&[Symbol("CERROR")]), plain],
        &[Symbol("RESTART-CASE"), List(&[Symbol("CERROR"), x]), plain],
        &[Symbol("RESTART-CASE"), List(&[Symbol("ERROR")]), plain],
        &[Symbol("DEFINE-CONDITION"), x, Nil, Nil],
        &[
            Symbol("DEFINE-CONDITION"),
            x,
            List(&[Symbol("ERROR")]),
            slots,
            List(&[Symbol("KEYWORD::REPORT"), Symbol("F")]),
            defaults,
        ],
    ];
    for &case in cases {
        let name = operator(case);
        let allocations = sweep(name, registered, form(case), |runtime, ctx, form| {
            expand(runtime, ctx, name, form).map(drop)
        })?;
        assert!(allocations > 0, "{case:?} allocates nothing");
    }
    Ok(())
}

#[test]
fn malformed_condition_macro_calls_are_refused() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let x = Symbol("X");
    let cases: &[&[Object<'_>]] = &[
        &[Symbol("CHECK-TYPE")],
        &[Symbol("CHECK-TYPE"), x],
        &[Symbol("ASSERT")],
        &[Symbol("WITH-SIMPLE-RESTART")],
        &[Symbol("WITH-SIMPLE-RESTART"), x],
        &[Symbol("WITH-SIMPLE-RESTART"), Nil],
        &[Symbol("DEFINE-CONDITION")],
        &[Symbol("DEFINE-CONDITION"), x],
        &[Symbol("DEFINE-CONDITION"), x, Nil],
        &[Symbol("DEFINE-CONDITION"), x, Nil, List(&[Fixnum(1)])],
        &[Symbol("DEFINE-CONDITION"), x, Nil, List(&[Dotted(&x, &x)])],
        &[Symbol("DEFINE-CONDITION"), x, Nil, Nil, Fixnum(1)],
    ];
    for &case in cases {
        let name = operator(case);
        let form = build(&runtime, &mut ctx, &List(case))?;
        let result = expand(&runtime, &mut ctx, name, &form);
        assert!(result.is_err(), "{case:?}: {result:?}");
        let _ = ctx.take_pending_lisp_error();
    }
    Ok(())
}

#[test]
fn control_macros_report_each_failed_allocation() -> Result<(), ObjectError> {
    let x = Symbol("X");
    let y = Symbol("Y");
    let end = List(&[Symbol("DONE"), x]);
    let step = List(&[Symbol("F"), x]);
    let stepped = List(&[List(&[x, Fixnum(1), step]), y]);
    let plain = List(&[List(&[x, Fixnum(1)]), y]);
    sweep_expansions(&[
        ("DO", &[stepped, end, Fixnum(2)]),
        ("PROG", &[plain, Fixnum(2)]),
        ("PROG2", &[x, y, Fixnum(2)]),
        ("NTH-VALUE", &[Fixnum(1), step]),
        ("COND", &[List(&[x]), List(&[y, Fixnum(1)])]),
    ])
}

#[test]
fn malformed_control_macro_calls_are_refused() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let x = Symbol("X");
    let one = Fixnum(1);
    let end = List(&[x]);
    let cases: &[&[Object<'_>]] = &[
        &[Symbol("WHEN")],
        &[Symbol("UNLESS")],
        &[Symbol("COND"), one],
        &[Symbol("COND"), Nil],
        &[Symbol("COND"), List(&[x, one]), Nil],
        &[Symbol("PROG1")],
        &[Symbol("PROG2")],
        &[Symbol("PROG2"), x],
        &[Symbol("NTH-VALUE")],
        &[Symbol("NTH-VALUE"), one],
        &[Symbol("DO")],
        &[Symbol("DO"), Nil],
        &[Symbol("DO"), Nil, Nil],
        &[Symbol("DO"), Nil, one],
        &[Symbol("DO"), one, end],
        &[Symbol("DO"), List(&[one]), end],
        &[Symbol("DO"), List(&[Dotted(&x, &one)]), end],
        &[Symbol("DO"), List(&[List(&[x, one, one, one])]), end],
        &[Symbol("PROG")],
        &[Symbol("PROG"), one],
        &[Symbol("PROG"), List(&[one])],
        &[Symbol("PROG"), List(&[Dotted(&x, &one)])],
        &[Symbol("PROG"), List(&[List(&[x, one, one])])],
    ];
    for &case in cases {
        let form = build(&runtime, &mut ctx, &List(case))?;
        let result = expand(&runtime, &mut ctx, operator(case), &form);
        assert_eq!(result, Err(ObjectError::TypeError), "{case:?}");
    }
    for name in ["WHEN", "RESTART-CASE"] {
        for form in [Nil, one, Dotted(&x, &one)] {
            let word = build(&runtime, &mut ctx, &form)?;
            let result = expand(&runtime, &mut ctx, name, &word);
            assert_eq!(result, Err(ObjectError::TypeError), "{name} {form:?}");
        }
    }
    Ok(())
}

/// Whether two forms are equal as trees of conses, symbols, and fixnums.
fn same_form(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    if !left.is_cons() || !right.is_cons() {
        return Ok(left == right);
    }
    Ok(same_form(ctx, car(ctx, left)?, car(ctx, right)?)?
        && same_form(ctx, cdr(ctx, left)?, cdr(ctx, right)?)?)
}

#[test]
fn a_bare_variable_is_bound_to_nil() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    for name in ["PROG", "PROG*"] {
        let mut expand = |variable: Object<'_>| {
            let form = [Symbol(name), List(&[variable]), Fixnum(1)];
            let form = build(&runtime, &mut ctx, &List(&form))?;
            let expansion = expand(&runtime, &mut ctx, name, &form)?;
            HeapRootedWord::new(&ctx, expansion)
        };
        let bare = expand(Symbol("X"))?;
        let explicit = expand(List(&[Symbol("X"), Nil]))?;
        assert!(same_form(&ctx, bare.get(), explicit.get())?, "{name}");
    }
    Ok(())
}

#[test]
fn storing_documentation_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let allocations = sweep(
        "DOCUMENTATION-SET",
        registered,
        |runtime, ctx| {
            let name = build(runtime, ctx, &Symbol("DOCUMENTED"))?;
            let kind = build(runtime, ctx, &Symbol("FUNCTION"))?;
            let text = make_string(ctx, runtime, &['d'])?;
            let text = HeapRootedWord::new(ctx, text)?;
            let arguments = list(ctx, runtime, &[name.get(), kind.get(), text.get()])?;
            HeapRootedWord::new(ctx, arguments)
        },
        |runtime, ctx, arguments| {
            let second = cdr(ctx, arguments.get())?;
            let third = cdr(ctx, second)?;
            let words = [
                car(ctx, arguments.get())?,
                car(ctx, second)?,
                car(ctx, third)?,
            ];
            let function = runtime
                .function(ctx, "NCL-EXT", "DOCUMENTATION-SET")
                .ok_or(ObjectError::UndefinedFunction)?;
            let function = FunctionObject::try_from(function)?;
            runtime.call_builtin(ctx, function, &words).map(drop)
        },
    )?;
    assert!(allocations > 0);
    Ok(())
}

#[test]
fn macro_definers_report_each_failed_allocation() -> Result<(), ObjectError> {
    let body = Symbol("X");
    let lambda_list = List(&[Symbol("X")]);
    let setf_name = List(&[Symbol("SETF"), Symbol("F")]);
    sweep_expansions(&[
        ("DEFMACRO", &[Symbol("M"), lambda_list, body]),
        ("DEFINE-COMPILER-MACRO", &[Symbol("F"), lambda_list, body]),
        ("DEFINE-COMPILER-MACRO", &[setf_name, lambda_list, body]),
    ])
}

#[test]
fn improper_macro_definitions_are_refused() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let one = Fixnum(1);
    let improper_name = Dotted(&Symbol("SETF"), &one);
    for (name, operands) in [
        ("DEFMACRO", Dotted(&Symbol("M"), &one)),
        ("DEFINE-COMPILER-MACRO", List(&[improper_name, Nil])),
    ] {
        let operands = build(&runtime, &mut ctx, &operands)?;
        let operator = symbol(&mut ctx, &runtime, name)?;
        let form = make_cons(&mut ctx, &runtime, operator, operands.get())?;
        let form = HeapRootedWord::new(&ctx, form)?;
        let result = expand(&runtime, &mut ctx, name, &form);
        assert!(result.is_err(), "{name}: {result:?}");
        let _ = ctx.take_pending_lisp_error();
    }
    Ok(())
}
