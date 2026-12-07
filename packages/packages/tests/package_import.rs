//! Package import rejects a non-symbol value without changing the package.

use ncl_object::{ObjectError, Package, Runtime, ThreadContext, Word, make_string};
use ncl_packages::PackageOperations;

#[test]
fn import_rejects_a_non_symbol_without_changing_the_internal_table() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut package = runtime.ensure_package(&mut ctx, "IMPORT-TYPE-CHECK")?;
    let package_token = ncl_object::push_root(&mut ctx, &mut package);
    let name = make_string(
        &mut ctx,
        &runtime,
        &"IMPORT-MISSING".chars().collect::<Vec<_>>(),
    )?;

    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, name),
        Ok(None)
    );
    assert_eq!(
        Package::from_word(package).import(&mut ctx, &runtime, name, Word::fixnum(1)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        Package::from_word(package).find_symbol(&mut ctx, name),
        Ok(None)
    );

    assert!(ncl_object::pop_root(&mut ctx, package_token));
    Ok(())
}
