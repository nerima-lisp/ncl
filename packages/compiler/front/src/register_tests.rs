use ncl_object::{
    ObjectError, Package, Runtime, StorageCondition, ThreadContext, Word, symbol_is_constant,
    symbol_value,
};

use super::{apply_kinds, lambda_list_keywords, register};
use crate::owned_symbols::{OWNED_SYMBOLS, OwnedSymbol, SymbolKind};

fn owned() -> Result<&'static OwnedSymbol, ObjectError> {
    OWNED_SYMBOLS
        .iter()
        .find(|owned| owned.name == "LAMBDA-LIST-KEYWORDS")
        .ok_or(ObjectError::Layout)
}

#[test]
fn lambda_list_keywords_propagates_each_allocation_failure() -> Result<(), ObjectError> {
    for allocations in 0..256 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(allocations)?;
        match lambda_list_keywords(&mut ctx, &runtime) {
            Ok(list) => {
                assert_ne!(list, Word::NIL);
                return Ok(());
            }
            Err(error) => assert_eq!(
                error,
                ObjectError::Storage(StorageCondition::CapacityExceeded)
            ),
        }
    }
    Err(ObjectError::Layout)
}

#[test]
fn lambda_list_keywords_propagates_package_creation_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let name = Package::from_word(package).name(&ctx)?;
    assert!(runtime.unregister_package_name(&mut ctx, name)?);
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    assert_eq!(
        lambda_list_keywords(&mut ctx, &runtime),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}

#[test]
fn lambda_list_keywords_registration_propagates_failures() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let (symbol, _) =
        Package::from_word(package).intern(&mut ctx, &runtime, "LAMBDA-LIST-KEYWORDS")?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    assert_eq!(
        apply_kinds(&mut ctx, &runtime, symbol, owned()?),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}

#[test]
fn constant_without_a_value_is_only_flagged() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let (symbol, _) = Package::from_word(package).intern(&mut ctx, &runtime, "NO-VALUE")?;
    let owned = OwnedSymbol {
        package: "COMMON-LISP",
        name: "NO-VALUE",
        kinds: &[SymbolKind::Constant],
    };
    apply_kinds(&mut ctx, &runtime, symbol, &owned)?;
    assert!(symbol_is_constant(&ctx, symbol)?);
    assert_eq!(symbol_value(&ctx, symbol)?, Word::UNBOUND);
    Ok(())
}

#[test]
fn flag_failures_propagate_for_variables_and_macros() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let kinds: [&'static [SymbolKind]; 2] = [&[SymbolKind::Variable], &[SymbolKind::Macro]];
    for kinds in kinds {
        let owned = OwnedSymbol {
            package: "COMMON-LISP",
            name: "NOT-A-SYMBOL",
            kinds,
        };
        assert_eq!(
            apply_kinds(&mut ctx, &runtime, Word::fixnum(0), &owned),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn register_flags_lambda_list_keywords_as_constant() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let (symbol, _) =
        Package::from_word(package).intern(&mut ctx, &runtime, "LAMBDA-LIST-KEYWORDS")?;
    assert!(symbol_is_constant(&ctx, symbol)?);
    assert_ne!(symbol_value(&ctx, symbol)?, Word::UNBOUND);
    Ok(())
}
