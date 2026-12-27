//! Tests for registering the numeric builtins into a runtime.

use ncl_object::{ObjectError, Package, Runtime, ThreadContext};

#[test]
fn registration_into_a_locked_extension_package_is_an_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "NCL-EXT")?;
    Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        ncl_lib_numbers::register(&runtime, &mut ctx),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
