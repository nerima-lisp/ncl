//! Package import rejects a non-symbol value without changing the package.

use ncl_object::{
    FindStatus, ObjectError, Package, Runtime, ThreadContext, Word, make_string, pop_root,
    push_root,
};
use ncl_packages::PackageOperations;

#[test]
fn import_rejects_a_non_symbol_without_changing_the_internal_table() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut package = runtime.ensure_package(&mut ctx, "IMPORT-TYPE-CHECK")?;
    let package_token = push_root(&mut ctx, &mut package);
    let mut keep_name = make_string(
        &mut ctx,
        &runtime,
        &"IMPORT-KEEP".chars().collect::<Vec<_>>(),
    )?;
    let keep_name_token = push_root(&mut ctx, &mut keep_name);
    let (mut keep_symbol, _) =
        Package::from_word(package).intern(&mut ctx, &runtime, "IMPORT-KEEP")?;
    let keep_symbol_token = push_root(&mut ctx, &mut keep_symbol);
    let mut missing_name = make_string(
        &mut ctx,
        &runtime,
        &"IMPORT-MISSING".chars().collect::<Vec<_>>(),
    )?;
    let missing_name_token = push_root(&mut ctx, &mut missing_name);

    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, keep_name),
        Ok(Some((keep_symbol, FindStatus::Internal)))
    );
    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, missing_name),
        Ok(None)
    );
    assert_eq!(
        Package::from_word(package).import(&mut ctx, &runtime, missing_name, Word::fixnum(1)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, missing_name),
        Ok(None)
    );
    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, keep_name),
        Ok(Some((keep_symbol, FindStatus::Internal)))
    );

    assert!(pop_root(&mut ctx, missing_name_token));
    assert!(pop_root(&mut ctx, keep_symbol_token));
    assert!(pop_root(&mut ctx, keep_name_token));
    assert!(pop_root(&mut ctx, package_token));
    Ok(())
}
