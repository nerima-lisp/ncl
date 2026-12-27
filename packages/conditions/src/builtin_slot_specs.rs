//! `MAKE-CONDITION` slot-initarg metadata for the built-in condition classes
//! real code constructs by hand.

use ncl_object::{Local, ObjectError, Runtime, Scope, ThreadContext, Word};

use crate::slots::{SlotSpec, keyword, set_slot_specs};

fn install_slots(
    runtime: &Runtime,
    scope: &mut Scope<'_>,
    class_name: &str,
    initarg_names: &[&str],
) -> Result<(), ObjectError> {
    let mut initargs = Vec::with_capacity(initarg_names.len());
    for initarg_name in initarg_names {
        let initarg_word = keyword(scope.context_mut(), runtime, initarg_name)?;
        initargs.push(scope.root(Local::<Word>::from_word(initarg_word)));
    }
    let class = runtime
        .class(scope.context_mut(), class_name)
        .ok_or(ObjectError::Layout)?;
    let slots: Vec<_> = initargs
        .into_iter()
        .map(|initarg| SlotSpec {
            initarg: scope.get(initarg).as_word(),
            initform: Word::NIL,
        })
        .collect();
    set_slot_specs(scope.context_mut(), runtime, class, &slots)
}

/// Install slot-initarg metadata for the handful of built-in condition
/// classes real code constructs by hand. Standard condition slots are installed
/// on their defining classes so reader and EOF conditions inherit `:stream`.
///
/// # Errors
/// Returns an object-layer error when a class is not registered or the
/// slot-spec list cannot be allocated.
pub fn install(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let format_control_word = keyword(scope.context_mut(), runtime, "FORMAT-CONTROL")?;
    let format_control = scope.root(Local::<Word>::from_word(format_control_word));
    let format_arguments_word = keyword(scope.context_mut(), runtime, "FORMAT-ARGUMENTS")?;
    let format_arguments = scope.root(Local::<Word>::from_word(format_arguments_word));
    // check-added-lines: allow(index) array literal, not indexing
    for name in [
        "SIMPLE-CONDITION",
        "SIMPLE-ERROR",
        "SIMPLE-WARNING",
        "SIMPLE-PROGRAM-ERROR",
    ] {
        let class = runtime
            .class(scope.context_mut(), name)
            .ok_or(ObjectError::Layout)?;
        let simple = [
            SlotSpec {
                initarg: scope.get(format_control).as_word(),
                initform: Word::NIL,
            },
            SlotSpec {
                initarg: scope.get(format_arguments).as_word(),
                initform: Word::NIL,
            },
        ];
        set_slot_specs(scope.context_mut(), runtime, class, &simple)?;
    }

    let datum_word = keyword(scope.context_mut(), runtime, "DATUM")?;
    let datum = scope.root(Local::<Word>::from_word(datum_word));
    let expected_type_word = keyword(scope.context_mut(), runtime, "EXPECTED-TYPE")?;
    let expected_type = scope.root(Local::<Word>::from_word(expected_type_word));
    let class = runtime
        .class(scope.context_mut(), "TYPE-ERROR")
        .ok_or(ObjectError::Layout)?;
    let type_error = [
        SlotSpec {
            initarg: scope.get(datum).as_word(),
            initform: Word::NIL,
        },
        SlotSpec {
            initarg: scope.get(expected_type).as_word(),
            initform: Word::NIL,
        },
    ];
    set_slot_specs(scope.context_mut(), runtime, class, &type_error)?;

    let operation_word = keyword(scope.context_mut(), runtime, "OPERATION")?;
    let operation = scope.root(Local::<Word>::from_word(operation_word));
    let operands_word = keyword(scope.context_mut(), runtime, "OPERANDS")?;
    let operands = scope.root(Local::<Word>::from_word(operands_word));
    for name in [
        "ARITHMETIC-ERROR",
        "DIVISION-BY-ZERO",
        "FLOATING-POINT-OVERFLOW",
        "FLOATING-POINT-UNDERFLOW",
        "FLOATING-POINT-INVALID-OPERATION",
        "FLOATING-POINT-INEXACT",
    ] {
        let class = runtime
            .class(scope.context_mut(), name)
            .ok_or(ObjectError::Layout)?;
        let arithmetic_error = [
            SlotSpec {
                initarg: scope.get(operation).as_word(),
                initform: Word::NIL,
            },
            SlotSpec {
                initarg: scope.get(operands).as_word(),
                initform: Word::NIL,
            },
        ];
        set_slot_specs(scope.context_mut(), runtime, class, &arithmetic_error)?;
    }

    install_slots(runtime, &mut scope, "PACKAGE-ERROR", &["PACKAGE"])?;
    install_slots(runtime, &mut scope, "STREAM-ERROR", &["STREAM"])?;
    install_slots(runtime, &mut scope, "FILE-ERROR", &["PATHNAME"])?;
    install_slots(runtime, &mut scope, "PRINT-NOT-READABLE", &["OBJECT"])?;

    install_slots(runtime, &mut scope, "CELL-ERROR", &["NAME"])?;
    install_slots(runtime, &mut scope, "UNBOUND-VARIABLE", &["NAME"])?;
    install_slots(runtime, &mut scope, "UNDEFINED-FUNCTION", &["NAME"])?;
    install_slots(runtime, &mut scope, "UNBOUND-SLOT", &["NAME", "INSTANCE"])?;
    Ok(())
}

#[cfg(test)]
#[path = "builtin_slot_specs/tests.rs"]
mod tests;
