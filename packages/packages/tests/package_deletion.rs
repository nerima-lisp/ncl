//! Deleting a package takes it off the lists of the packages related to it, and gives up only
//! the names it still has.

use ncl_object::package::{USE_LIST, USED_BY};
use ncl_object::{ObjectError, Package, Runtime, ThreadContext, Word, make_string, put};
use ncl_packages::{PackageListOperations, PackageOperations, RuntimePackageOperations};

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

/// A deleted package, and a live one that has since taken its name and its nickname.
fn successor() -> Result<(Runtime, ThreadContext, Package, Package), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let deleted = Package::from_word(runtime.ensure_package(&mut ctx, "DELETION-OLD")?);
    let nickname = make_string(&mut ctx, &runtime, &['N', 'I', 'C', 'K'])?;
    deleted.add_nickname(&mut ctx, &runtime, nickname)?;
    assert!(runtime.delete_package(&mut ctx, deleted)?);
    assert_eq!(runtime.find_package(&ctx, "NICK"), None);
    let live = Package::from_word(runtime.ensure_package(&mut ctx, "DELETION-OLD")?);
    live.add_nickname(&mut ctx, &runtime, nickname)?;
    Ok((runtime, ctx, deleted, live))
}

#[test]
fn deleting_again_keeps_the_names_another_package_took() -> Result<(), ObjectError> {
    let (runtime, mut ctx, deleted, live) = successor()?;
    assert!(!runtime.delete_package(&mut ctx, deleted)?);
    for name in ["DELETION-OLD", "NICK"] {
        assert_eq!(
            runtime.find_package(&ctx, name),
            Some(live.as_word()),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn renaming_a_deleted_package_keeps_the_names_another_package_took() -> Result<(), ObjectError> {
    let (runtime, mut ctx, deleted, live) = successor()?;
    let name = make_string(&mut ctx, &runtime, &['N', 'E', 'W'])?;
    runtime.rename_package(&mut ctx, deleted, name, Word::NIL)?;
    for name in ["DELETION-OLD", "NICK"] {
        assert_eq!(
            runtime.find_package(&ctx, name),
            Some(live.as_word()),
            "{name}"
        );
    }
    Ok(())
}
