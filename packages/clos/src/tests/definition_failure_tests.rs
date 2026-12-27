//! Expanding a CLOS definition reports a failed allocation wherever it happens,
//! and the same form expands once memory is available again.

use super::defstruct_option_shape_tests::{Datum, L, S, build};
use super::*;
use Datum::{Keyword as K, Standard as C};
use ncl_object::{Handle, StorageCondition};

pub(super) const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; an attempt allocates far fewer times than this.
pub(super) const ALLOCATION_LIMIT: usize = 4096;
pub(super) const EXPANDED: &str = "PROGN";
pub(super) const REJECTED: &str = "%CLOS-DEFINITION-ERROR";

pub(super) type Expander = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;
type Prepare = fn(&Runtime, &mut ThreadContext) -> Result<(), ObjectError>;
type Definition<'a> = (Expander, &'a [Datum<'a>]);

/// The expansions of DEFGENERIC and DEFMETHOD look up no class or function.
const WITHOUT_BUILTINS: Prepare = |_, _| Ok(());

const fn number(value: i64) -> Datum<'static> {
    Datum::Word(Word::fixnum(value))
}

/// Expand `form` and return the operator of the expansion.
pub(super) fn expand<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    expander: Expander,
    form: Handle<'ctx>,
) -> Result<String, ObjectError> {
    let input = [scope.get(form).as_word()];
    let expansion = expander(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&input),
        &mut MultipleValues::new(),
    )?;
    let operator = ncl_object::car(scope.context(), expansion)?;
    symbol_name_string(scope.context(), operator)
}

/// Fail each allocation of expanding `definition` in turn, in a fresh runtime
/// that `prepare` set up and that has expanded `before`, until the expansion has the `expected` operator.
fn sweep(
    prepare: Prepare,
    before: &[Definition<'_>],
    definition: Definition<'_>,
    expected: &str,
) -> Result<(), ObjectError> {
    let (expander, form) = definition;
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        prepare(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        for (expander, form) in before {
            let form = build(&mut scope, &runtime, L(form))?;
            assert_eq!(expand(&mut scope, &runtime, *expander, form)?, EXPANDED);
        }
        let form = build(&mut scope, &runtime, L(form))?;
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = expand(&mut scope, &runtime, expander, form);
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        match result.as_deref() {
            Ok(operator) if operator == expected => {
                assert!(count > 0);
                return Ok(());
            }
            // DEFGENERIC turns a failure inside an option into a rejection.
            Ok(operator) => assert_eq!(operator, REJECTED, "after {count} allocations"),
            Err(error) => assert_eq!(*error, EXHAUSTED, "after {count} allocations"),
        }
        assert_eq!(
            expand(&mut scope, &runtime, expander, form)?,
            expected,
            "retry after {count} allocations"
        );
    }
    Err(EXHAUSTED)
}

#[test]
fn a_class_definition_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let slots = [
        L(&[
            S("WIDTH"),
            K("INITARG"),
            K("WIDTH"),
            K("INITARG"),
            K("W"),
            K("INITFORM"),
            number(1),
            K("READER"),
            S("WIDTH-OF"),
            K("WRITER"),
            S("SET-WIDTH"),
            K("ACCESSOR"),
            S("WIDTH"),
        ]),
        L(&[S("COUNT"), K("ALLOCATION"), K("CLASS")]),
    ];
    sweep(
        register,
        &[],
        (
            defclass_macro_builtin,
            &[
                C("DEFCLASS"),
                S("BOX"),
                L(&[]),
                L(&slots),
                L(&[K("DOCUMENTATION"), Datum::Text("a box")]),
                L(&[K("DEFAULT-INITARGS"), K("WIDTH"), number(2)]),
            ],
        ),
        EXPANDED,
    )
}

#[test]
fn a_class_with_two_superclasses_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        register,
        &[
            (defclass_macro_builtin, &[C("DEFCLASS"), S("LEFT")]),
            (defclass_macro_builtin, &[C("DEFCLASS"), S("RIGHT")]),
        ],
        (
            defclass_macro_builtin,
            &[C("DEFCLASS"), S("BOTH"), L(&[S("LEFT"), S("RIGHT")])],
        ),
        EXPANDED,
    )
}

/// CLHS DEFCLASS: a slot name given twice is a `program-error`.
#[test]
fn a_rejected_class_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        register,
        &[],
        (
            defclass_macro_builtin,
            &[C("DEFCLASS"), S("BOX"), L(&[]), L(&[S("A"), S("A")])],
        ),
        REJECTED,
    )
}

#[test]
fn a_generic_definition_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        WITHOUT_BUILTINS,
        &[],
        (
            defgeneric_macro_builtin,
            &[
                C("DEFGENERIC"),
                S("AREA"),
                L(&[S("SHAPE"), S("UNIT")]),
                L(&[K("ARGUMENT-PRECEDENCE-ORDER"), S("UNIT"), S("SHAPE")]),
                L(&[K("METHOD-COMBINATION"), C("+"), K("MOST-SPECIFIC-LAST")]),
                L(&[
                    K("METHOD"),
                    C("+"),
                    L(&[L(&[S("SHAPE"), C("INTEGER")]), S("UNIT")]),
                    S("SHAPE"),
                ]),
            ],
        ),
        EXPANDED,
    )
}

#[test]
fn a_setf_generic_definition_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for place in [S("PLACE"), Datum::Uninterned("PLACE")] {
        sweep(
            WITHOUT_BUILTINS,
            &[],
            (
                defgeneric_macro_builtin,
                &[
                    C("DEFGENERIC"),
                    L(&[C("SETF"), place]),
                    L(&[S("VALUE"), S("SHAPE")]),
                ],
            ),
            EXPANDED,
        )?;
    }
    Ok(())
}

#[test]
fn a_method_definition_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        WITHOUT_BUILTINS,
        &[],
        (
            defmethod_macro_builtin,
            &[
                C("DEFMETHOD"),
                S("PAINT"),
                K("AROUND"),
                L(&[
                    L(&[S("SHAPE"), C("INTEGER")]),
                    S("COLOR"),
                    C("&KEY"),
                    S("SIZE"),
                ]),
                Datum::Text("paint"),
                L(&[C("CALL-NEXT-METHOD")]),
                L(&[
                    C("CALL-NEXT-METHOD"),
                    S("SHAPE"),
                    L(&[C("LIST"), S("COLOR")]),
                ]),
                L(&[C("NEXT-METHOD-P")]),
                L(&[
                    C("LAMBDA"),
                    L(&[S("X")]),
                    L(&[C("LIST"), S("X"), L(&[C("CALL-NEXT-METHOD")])]),
                ]),
            ],
        ),
        EXPANDED,
    )
}

#[test]
fn a_setf_method_definition_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        WITHOUT_BUILTINS,
        &[],
        (
            defmethod_macro_builtin,
            &[
                C("DEFMETHOD"),
                L(&[C("SETF"), S("PLACE")]),
                L(&[S("VALUE"), L(&[S("SHAPE"), C("INTEGER")])]),
                S("VALUE"),
            ],
        ),
        EXPANDED,
    )
}

#[test]
fn an_initialization_method_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(
        WITHOUT_BUILTINS,
        &[],
        (
            defmethod_macro_builtin,
            &[
                C("DEFMETHOD"),
                C("INITIALIZE-INSTANCE"),
                K("AFTER"),
                L(&[L(&[S("SHAPE"), C("STANDARD-OBJECT")]), C("&KEY")]),
                S("SHAPE"),
            ],
        ),
        EXPANDED,
    )
}
