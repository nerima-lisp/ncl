#![expect(clippy::unwrap_used, reason = "tests assert on registration failures")]

use ncl_object::symbol_is_constant;
use ncl_sys::StorageCondition;

use super::*;

const UNREGISTERED: ObjectError = ObjectError::Storage(StorageCondition::ThreadNotRegistered);

#[test]
fn a_constant_row_marks_its_symbol_constant() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let package = runtime.ensure_package(&mut ctx, "NCL-THREADS").unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "+PROBE+")
        .unwrap();
    let row = SymbolRow {
        package: "NCL-THREADS",
        name: "+PROBE+",
        kind: SymbolKind::Constant,
    };

    apply_kind(&runtime, &mut ctx, &row, symbol).unwrap();

    assert!(symbol_is_constant(&ctx, symbol).unwrap());
}

#[test]
fn registration_steps_report_an_unregistered_context() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    let row = SymbolRow {
        package: "NCL-THREADS",
        name: "PROBE",
        kind: SymbolKind::Macro,
    };

    // A package lookup already fails without a registered thread.
    assert!(register_row(&runtime, &mut ctx, &row).is_err());
    assert!(install_classes(&runtime, &mut ctx).is_err());
    assert_eq!(
        apply_kind(&runtime, &mut ctx, &row, Word::NIL),
        Err(UNREGISTERED)
    );
    assert_eq!(
        class_descriptor(&mut ctx, &runtime, "MUTEX"),
        Err(UNREGISTERED)
    );
}

#[test]
fn registration_reports_a_locked_package() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register(&runtime, &mut ctx).unwrap();
    let package = runtime.ensure_package(&mut ctx, "NCL-THREADS").unwrap();
    Package::from_word(package)
        .set_locked(&mut ctx, true)
        .unwrap();
    let row = SymbolRow {
        package: "NCL-THREADS",
        name: "PROBE",
        kind: SymbolKind::Function,
    };

    assert_eq!(register(&runtime, &mut ctx), Err(ObjectError::TypeError));
    assert_eq!(
        register_row(&runtime, &mut ctx, &row),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        install_classes(&runtime, &mut ctx),
        Err(ObjectError::TypeError)
    );
}
