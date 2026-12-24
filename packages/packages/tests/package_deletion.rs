//! Deleting a package takes it off the lists of the packages related to it.

use ncl_object::package::{USE_LIST, USED_BY};
use ncl_object::{ObjectError, Package, Runtime, ThreadContext, Word, put};
use ncl_packages::{PackageListOperations, RuntimePackageOperations};

/// A package between one it uses and one that uses it.
struct Chain {
    runtime: Runtime,
    ctx: ThreadContext,
    used: Package,
    middle: Package,
    dependent: Package,
}

fn chain() -> Result<Chain, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let used = Package::from_word(runtime.ensure_package(&mut ctx, "DELETION-USED")?);
    let middle = Package::from_word(runtime.ensure_package(&mut ctx, "DELETION-MIDDLE")?);
    let dependent = Package::from_word(runtime.ensure_package(&mut ctx, "DELETION-USER")?);
    middle.use_package(&mut ctx, &runtime, used.as_word())?;
    dependent.use_package(&mut ctx, &runtime, middle.as_word())?;
    Ok(Chain {
        runtime,
        ctx,
        used,
        middle,
        dependent,
    })
}

#[test]
fn deletion_detaches_the_package_from_both_sides() -> Result<(), ObjectError> {
    let Chain {
        runtime,
        mut ctx,
        used,
        middle,
        dependent,
    } = chain()?;
    assert!(runtime.delete_package(&mut ctx, middle)?);
    for list in [
        used.used_by_list(&ctx)?,
        middle.use_list(&ctx)?,
        middle.used_by_list(&ctx)?,
        dependent.use_list(&ctx)?,
    ] {
        assert_eq!(list, Word::NIL);
    }
    assert_eq!(runtime.find_package(&ctx, "DELETION-MIDDLE"), None);
    Ok(())
}

#[test]
fn a_locked_user_keeps_the_package_and_every_list() -> Result<(), ObjectError> {
    let Chain {
        runtime,
        mut ctx,
        used,
        middle,
        dependent,
    } = chain()?;
    dependent.set_locked(&mut ctx, true)?;
    assert_eq!(
        runtime.delete_package(&mut ctx, middle),
        Err(ObjectError::TypeError)
    );
    for list in [
        used.used_by_list(&ctx)?,
        middle.use_list(&ctx)?,
        middle.used_by_list(&ctx)?,
        dependent.use_list(&ctx)?,
    ] {
        assert_ne!(list, Word::NIL);
    }
    assert_eq!(
        runtime.find_package(&ctx, "DELETION-MIDDLE"),
        Some(middle.as_word())
    );
    Ok(())
}

#[test]
fn a_malformed_list_stops_the_deletion() -> Result<(), ObjectError> {
    for slot in [USED_BY, USE_LIST] {
        let Chain {
            runtime,
            mut ctx,
            middle,
            ..
        } = chain()?;
        put(&mut ctx, middle.as_word(), slot, Word::TRUE)?;
        assert_eq!(
            runtime.delete_package(&mut ctx, middle),
            Err(ObjectError::Layout)
        );
        assert_eq!(
            runtime.find_package(&ctx, "DELETION-MIDDLE"),
            Some(middle.as_word())
        );
    }
    Ok(())
}
