//! Registration reports a package that refuses new builtins.

use ncl_object::{ObjectError, Package, Runtime, ThreadContext};

#[test]
fn registration_fails_when_the_extension_package_is_locked() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime)?;
    Package::from_word(runtime.ensure_package(&mut ctx, "NCL-EXT")?).set_locked(&mut ctx, true)?;

    assert_eq!(
        ncl_lib_numbers::register(&runtime),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
