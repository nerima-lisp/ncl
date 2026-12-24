//! Conflict queries fail closed on a package whose tables or lists are not valid.

use ncl_object::package::{EXTERNAL, INTERNAL, SHADOWING, USE_LIST, USED_BY};
use ncl_object::{ObjectError, Package, Runtime, ThreadContext, Word, make_string, put};
use ncl_packages::{PackageConflicts, PackageListOperations, PackageOperations};

/// `USER` shadows `N` and uses `ONE` and `TWO`, which export different symbols of that name.
struct Fixture {
    ctx: ThreadContext,
    runtime: Runtime,
    user: Package,
    one: Package,
    two: Package,
    name: Word,
}

fn fixture() -> Result<Fixture, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    for exporter in ["ONE", "TWO"] {
        let exporter = Package::from_word(runtime.ensure_package(&mut ctx, exporter)?);
        exporter.intern(&mut ctx, &runtime, "N")?;
        let name = make_string(&mut ctx, &runtime, &['N'])?;
        exporter.export(&mut ctx, &runtime, name)?;
    }
    runtime.ensure_package(&mut ctx, "USER")?;
    let name = make_string(&mut ctx, &runtime, &['N'])?;
    let [user, one, two] = ["USER", "ONE", "TWO"].map(|name| {
        runtime
            .find_package(&ctx, name)
            .map(Package::from_word)
            .ok_or(ObjectError::Layout)
    });
    let (user, one, two) = (user?, one?, two?);
    user.shadow(&mut ctx, &runtime, name)?;
    user.use_package(&mut ctx, &runtime, one.as_word())?;
    user.use_package(&mut ctx, &runtime, two.as_word())?;
    Ok(Fixture {
        ctx,
        runtime,
        user,
        one,
        two,
        name,
    })
}

fn assert_rejected<T: std::fmt::Debug>(result: &Result<T, ObjectError>) {
    assert!(
        matches!(result, Err(ObjectError::TypeError | ObjectError::Layout)),
        "{result:?}"
    );
}

#[test]
fn export_conflicts_reject_corrupted_users() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    let symbol = f.user.intern(&mut f.ctx, &f.runtime, "OTHER")?.0;
    put(&mut f.ctx, f.one.as_word(), USED_BY, Word::fixnum(1))?;
    assert_rejected(&f.one.users_in_conflict(&mut f.ctx, f.name, symbol));

    for slot in [INTERNAL, SHADOWING] {
        let mut f = fixture()?;
        let symbol = f.user.intern(&mut f.ctx, &f.runtime, "OTHER")?.0;
        put(&mut f.ctx, f.user.as_word(), slot, Word::fixnum(1))?;
        assert_rejected(&f.one.users_in_conflict(&mut f.ctx, f.name, symbol));
    }
    Ok(())
}

#[test]
fn use_conflicts_reject_corrupted_packages() -> Result<(), ObjectError> {
    for slot in [INTERNAL, SHADOWING, USE_LIST] {
        let mut f = fixture()?;
        let used = f.runtime.ensure_package(&mut f.ctx, "THREE")?;
        let used = Package::from_word(used);
        used.intern(&mut f.ctx, &f.runtime, "N")?;
        used.export(&mut f.ctx, &f.runtime, f.name)?;
        assert!(
            f.user
                .symbols_in_conflict(&mut f.ctx, used.as_word())?
                .is_empty()
        );
        put(&mut f.ctx, f.user.as_word(), slot, Word::fixnum(1))?;
        assert_rejected(&f.user.symbols_in_conflict(&mut f.ctx, used.as_word()));
    }

    let mut f = fixture()?;
    let stray = Word::fixnum(1);
    assert_rejected(&f.user.symbols_in_conflict(&mut f.ctx, stray));
    assert_rejected(&Package::from_word(stray).symbols_in_conflict(&mut f.ctx, f.one.as_word()));
    Ok(())
}

#[test]
fn conflicts_between_exporters_reject_corrupted_packages() -> Result<(), ObjectError> {
    for on_first in [true, false] {
        let mut f = fixture()?;
        let corrupted = if on_first { f.one } else { f.two };
        put(&mut f.ctx, corrupted.as_word(), EXTERNAL, Word::fixnum(1))?;
        assert_rejected(&f.one.exports_conflict(&mut f.ctx, f.two.as_word(), None));
    }
    for slot in [INTERNAL, SHADOWING] {
        let mut f = fixture()?;
        put(&mut f.ctx, f.user.as_word(), slot, Word::fixnum(1))?;
        let user = Some(f.user);
        assert_rejected(&f.one.exports_conflict(&mut f.ctx, f.two.as_word(), user));
    }
    Ok(())
}

#[test]
fn replacements_reject_corrupted_packages() -> Result<(), ObjectError> {
    for slot in [INTERNAL, SHADOWING, USE_LIST] {
        let mut f = fixture()?;
        assert!(
            f.user
                .replacement_after_unintern(&mut f.ctx, f.name)?
                .is_some()
        );
        put(&mut f.ctx, f.user.as_word(), slot, Word::fixnum(1))?;
        assert_rejected(&f.user.replacement_after_unintern(&mut f.ctx, f.name));
    }
    Ok(())
}
