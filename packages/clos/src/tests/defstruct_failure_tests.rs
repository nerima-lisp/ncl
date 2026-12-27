use super::defstruct_option_shape_tests::{Datum, L, S, build};
use super::*;
use ncl_object::{Handle, StorageCondition};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; a definition allocates far fewer times than this.
const ALLOCATION_LIMIT: usize = 4096;

type Definition<'a> = &'a [Datum<'a>];

const fn number(value: i64) -> Datum<'static> {
    Datum::Word(Word::fixnum(value))
}

fn runtime_with_package() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    Ok((runtime, ctx))
}

fn form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    definition: Definition<'_>,
) -> Result<Handle<'ctx>, ObjectError> {
    let defstruct = scope.intern(runtime, COMMON_LISP, "DEFSTRUCT")?;
    let mut items = vec![Datum::Word(scope.get(defstruct).as_word())];
    items.extend_from_slice(definition);
    build(scope, runtime, L(&items))
}

fn expand(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    definition: Definition<'_>,
) -> Result<Word, ObjectError> {
    let form = form(scope, runtime, definition)?;
    let input = [scope.get(form).as_word()];
    defstruct_macro_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )
}

/// Fail each allocation of expanding `tail` in turn, in a fresh runtime that
/// has expanded `before`, until the expansion ends the way `outcome` says.
fn sweep(
    before: &[Definition<'_>],
    tail: Definition<'_>,
    outcome: Result<(), ObjectError>,
) -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = runtime_with_package()?;
        let mut scope = Scope::new(&mut ctx);
        for definition in before {
            expand(&mut scope, &runtime, definition)?;
        }
        let form = form(&mut scope, &runtime, tail)?;
        let input = [scope.get(form).as_word()];
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = defstruct_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&input),
            &mut MultipleValues::new(),
        )
        .map(|_| ());
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result != Err(EXHAUSTED) {
            assert_eq!(result, outcome, "after {count} allocations");
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(EXHAUSTED)
}

const POINT: Definition<'static> = &[S("POINT"), S("X"), S("Y")];
const ROW: Definition<'static> = &[
    L(&[
        S("ROW"),
        L(&[Datum::Keyword("TYPE"), S("LIST")]),
        Datum::Keyword("NAMED"),
    ]),
    S("X"),
];

#[test]
fn structure_class_definitions_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(&[], POINT, Ok(()))?;
    sweep(
        &[POINT],
        &[
            L(&[
                S("POINT3"),
                L(&[Datum::Keyword("INCLUDE"), S("POINT")]),
                L(&[
                    Datum::Keyword("CONSTRUCTOR"),
                    S("NEW-POINT3"),
                    L(&[S("X"), S("&OPTIONAL"), S("Z"), S("&AUX"), S("Y")]),
                ]),
            ]),
            L(&[
                S("Z"),
                number(1),
                Datum::Keyword("READ-ONLY"),
                Datum::Word(Word::TRUE),
            ]),
        ],
        Ok(()),
    )?;
    sweep(
        &[POINT],
        &[L(&[S("BARE"), L(&[Datum::Keyword("CONC-NAME")])]), S("W")],
        Ok(()),
    )
}

#[test]
fn typed_definitions_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        &[ROW],
        &[
            L(&[
                S("WIDE-ROW"),
                L(&[Datum::Keyword("TYPE"), S("LIST")]),
                Datum::Keyword("NAMED"),
                L(&[Datum::Keyword("INCLUDE"), S("ROW")]),
            ]),
            S("Y"),
        ],
        Ok(()),
    )?;
    sweep(
        &[],
        &[
            L(&[
                S("CELL"),
                L(&[Datum::Keyword("TYPE"), S("VECTOR")]),
                Datum::Keyword("NAMED"),
            ]),
            S("X"),
        ],
        Ok(()),
    )?;
    // Redefining the name as a class forgets the sequence layout.
    sweep(&[ROW], &[S("ROW"), S("X")], Ok(()))
}

#[test]
fn rejected_typed_definitions_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        &[],
        &[
            L(&[
                S("ANONYMOUS"),
                L(&[Datum::Keyword("TYPE"), S("LIST")]),
                L(&[Datum::Keyword("PREDICATE"), S("ANONYMOUS-P")]),
            ]),
            S("X"),
        ],
        Err(ObjectError::TypeError),
    )?;
    sweep(
        &[],
        &[
            L(&[
                S("NUMBERS"),
                L(&[Datum::Keyword("TYPE"), L(&[S("VECTOR"), S("FIXNUM")])]),
                Datum::Keyword("NAMED"),
            ]),
            S("X"),
        ],
        Err(ObjectError::TypeError),
    )
}

#[test]
fn definitions_need_a_package_in_the_current_package_variable() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    assert_eq!(
        make_current_package(&mut ctx, &runtime, "NO-SUCH-PACKAGE"),
        Err(ObjectError::TypeError)
    );
    let mut scope = Scope::new(&mut ctx);
    assert!(expand(&mut scope, &runtime, POINT).is_err());
    let variable = scope.intern(&runtime, COMMON_LISP, "*PACKAGE*")?;
    let variable = scope.get(variable).as_word();
    ncl_object::set_symbol_value(scope.context_mut(), variable, Word::fixnum(1))?;
    assert_eq!(
        expand(&mut scope, &runtime, POINT),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

/// Lisp can overwrite the properties an including definition reads back, so
/// every malformed shape must be reported.
#[test]
fn including_definitions_reject_malformed_properties() -> Result<(), ObjectError> {
    let readers = S("%STRUCTURE-READERS");
    let layout = S("%STRUCTURE-SEQUENCE-LAYOUT");
    let class_child: Definition<'_> = &[
        L(&[S("CHILD"), L(&[Datum::Keyword("INCLUDE"), S("POINT")])]),
        S("Z"),
    ];
    let typed_child: Definition<'_> = &[
        L(&[
            S("CHILD"),
            L(&[Datum::Keyword("TYPE"), S("LIST")]),
            L(&[Datum::Keyword("INCLUDE"), S("ROW")]),
        ]),
        S("Z"),
    ];
    let cases: &[(Definition<'_>, &str, Datum<'_>, Definition<'_>)] = &[
        (POINT, "POINT", number(1), class_child),
        (POINT, "POINT", L(&[readers, number(1)]), class_child),
        (POINT, "POINT", L(&[readers, L(&[number(1)])]), class_child),
        (
            POINT,
            "POINT",
            L(&[readers, L(&[L(&[S("POINT-X")])])]),
            class_child,
        ),
        (ROW, "ROW", number(1), typed_child),
        (ROW, "ROW", L(&[layout, number(1)]), typed_child),
        (
            ROW,
            "ROW",
            L(&[layout, L(&[S("LIST"), number(1)])]),
            typed_child,
        ),
    ];
    for (case, (parent, name, plist, child)) in cases.iter().enumerate() {
        let (runtime, mut ctx) = runtime_with_package()?;
        let mut scope = Scope::new(&mut ctx);
        expand(&mut scope, &runtime, parent)?;
        let name = scope.intern(&runtime, "NCL", name)?;
        let plist = build(&mut scope, &runtime, *plist)?;
        let name = scope.get(name).as_word();
        let plist = scope.get(plist).as_word();
        ncl_object::set_symbol_plist(scope.context_mut(), name, plist)?;
        assert!(expand(&mut scope, &runtime, child).is_err(), "case {case}");
    }
    Ok(())
}

/// A reader entry whose tail is not a list has no cell position to read.
#[test]
fn including_definitions_reject_a_dotted_reader_entry() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_package()?;
    let mut scope = Scope::new(&mut ctx);
    expand(&mut scope, &runtime, POINT)?;
    let name = scope.intern(&runtime, "NCL", "POINT")?;
    let plist = build(
        &mut scope,
        &runtime,
        L(&[S("%STRUCTURE-READERS"), L(&[L(&[S("POINT-X")])])]),
    )?;
    let name = scope.get(name).as_word();
    let plist = scope.get(plist).as_word();
    let entries = ncl_object::car(scope.context(), ncl_object::cdr(scope.context(), plist)?)?;
    let entry = ncl_object::car(scope.context(), entries)?;
    ncl_object::rplacd(scope.context_mut(), entry, Word::fixnum(1))?;
    ncl_object::set_symbol_plist(scope.context_mut(), name, plist)?;
    let child: Definition<'_> = &[
        L(&[S("CHILD"), L(&[Datum::Keyword("INCLUDE"), S("POINT")])]),
        S("Z"),
    ];
    assert_eq!(
        expand(&mut scope, &runtime, child),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

/// EVAL signals what the converter made of the rejection, so it must be pending.
#[test]
fn an_offset_beyond_the_heap_leaves_its_condition_pending() -> Result<(), ObjectError> {
    const WIDE: Definition<'static> = &[
        L(&[
            S("WIDE"),
            L(&[Datum::Keyword("TYPE"), S("VECTOR")]),
            L(&[Datum::Keyword("INITIAL-OFFSET"), number(1 << 40)]),
        ]),
        S("X"),
    ];
    let (runtime, mut ctx) = runtime_with_package()?;
    let mut scope = Scope::new(&mut ctx);

    assert_eq!(expand(&mut scope, &runtime, WIDE), Err(EXHAUSTED));
    assert_eq!(scope.context_mut().take_pending_condition(), None);

    runtime.register_lisp_error_converter(|_, _, _| Ok(Word::fixnum(7)));
    assert_eq!(expand(&mut scope, &runtime, WIDE), Err(EXHAUSTED));
    assert_eq!(
        scope.context_mut().take_pending_condition(),
        Some(Word::fixnum(7))
    );

    runtime.register_lisp_error_converter(|_, _, _| Err(ObjectError::Layout));
    assert_eq!(expand(&mut scope, &runtime, WIDE), Err(ObjectError::Layout));
    assert_eq!(scope.context_mut().take_pending_condition(), None);
    Ok(())
}
