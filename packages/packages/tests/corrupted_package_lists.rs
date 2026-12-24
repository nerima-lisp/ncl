//! List operations fail closed on a package whose lists are not lists.

use ncl_hash_tables::HashTable;
use ncl_object::package::{EXTERNAL, INTERNAL, SHADOWING, USE_LIST, USED_BY};
use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, get, make_cons, make_string, put, widetag,
};
use ncl_packages::{PackageListOperations, RuntimePackageOperations};

struct Fixture {
    runtime: Runtime,
    ctx: ThreadContext,
    package: Package,
    other: Package,
    name: Word,
}

fn fixture() -> Result<Fixture, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = Package::from_word(runtime.ensure_package(&mut ctx, "CORRUPTED")?);
    let other = Package::from_word(runtime.ensure_package(&mut ctx, "NEIGHBOUR")?);
    let name = make_string(&mut ctx, &runtime, &['N'])?;
    Ok(Fixture {
        runtime,
        ctx,
        package,
        other,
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
fn use_and_unuse_reject_a_corrupted_relation() -> Result<(), ObjectError> {
    for (on_other, slot) in [(false, USE_LIST), (true, USED_BY)] {
        let mut f = fixture()?;
        let object = if on_other { f.other } else { f.package };
        put(&mut f.ctx, object.as_word(), slot, Word::fixnum(1))?;
        assert_rejected(
            &f.package
                .use_package(&mut f.ctx, &f.runtime, f.other.as_word()),
        );

        let mut f = fixture()?;
        f.package
            .use_package(&mut f.ctx, &f.runtime, f.other.as_word())?;
        let object = if on_other { f.other } else { f.package };
        put(&mut f.ctx, object.as_word(), slot, Word::fixnum(1))?;
        assert_rejected(&f.package.unuse_package(&mut f.ctx, f.other.as_word()));
    }
    Ok(())
}

#[test]
fn shadowing_operations_reject_a_corrupted_shadowing_list() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    let symbol = f.package.intern(&mut f.ctx, &f.runtime, "N")?;
    put(&mut f.ctx, f.package.as_word(), SHADOWING, Word::fixnum(1))?;

    assert_rejected(&f.package.shadow(&mut f.ctx, &f.runtime, f.name));
    assert_rejected(&f.package.shadowing_import(&mut f.ctx, &f.runtime, symbol.0));
    assert_rejected(&f.package.unintern(&mut f.ctx, &f.runtime, f.name));
    Ok(())
}

#[test]
fn unintern_rejects_a_corrupted_use_list_behind_a_shadowing_symbol() -> Result<(), ObjectError> {
    for element in [None, Some(Word::fixnum(1))] {
        let mut f = fixture()?;
        f.package.shadow(&mut f.ctx, &f.runtime, f.name)?;
        let list = match element {
            Some(element) => make_cons(&mut f.ctx, &f.runtime, element, Word::NIL)?,
            None => Word::fixnum(1),
        };
        put(&mut f.ctx, f.package.as_word(), USE_LIST, list)?;

        assert_rejected(&f.package.unintern(&mut f.ctx, &f.runtime, f.name));
    }
    Ok(())
}

#[test]
fn deletion_rejects_a_corrupted_relation() -> Result<(), ObjectError> {
    for slot in [USE_LIST, USED_BY] {
        let mut f = fixture()?;
        put(&mut f.ctx, f.package.as_word(), slot, Word::fixnum(1))?;

        assert_rejected(&f.runtime.delete_package(&mut f.ctx, f.package));
    }
    Ok(())
}

#[test]
fn unintern_leaves_the_shadowing_list_alone_for_other_names() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    f.package.shadow(&mut f.ctx, &f.runtime, f.name)?;
    let shadowing = f.package.shadowing_symbols(&f.ctx)?;
    let absent = make_string(&mut f.ctx, &f.runtime, &['A'])?;
    assert!(!f.package.unintern(&mut f.ctx, &f.runtime, absent)?);

    f.package.intern(&mut f.ctx, &f.runtime, "PLAIN")?;
    let plain = make_string(&mut f.ctx, &f.runtime, &['P', 'L', 'A', 'I', 'N'])?;
    assert!(f.package.unintern(&mut f.ctx, &f.runtime, plain)?);
    assert_eq!(f.package.shadowing_symbols(&f.ctx)?, shadowing);
    Ok(())
}

#[test]
fn a_second_shadowing_import_walks_past_the_first() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    let first = f.other.intern(&mut f.ctx, &f.runtime, "FIRST")?;
    let second = f.other.intern(&mut f.ctx, &f.runtime, "SECOND")?;
    f.package
        .shadowing_import(&mut f.ctx, &f.runtime, first.0)?;
    f.package
        .shadowing_import(&mut f.ctx, &f.runtime, second.0)?;
    let shadowing = f.package.shadowing_symbols(&f.ctx)?;

    f.package
        .shadowing_import(&mut f.ctx, &f.runtime, first.0)?;
    assert_eq!(f.package.shadowing_symbols(&f.ctx)?, shadowing);
    Ok(())
}

#[test]
fn unintern_rejects_a_table_entry_that_is_not_a_symbol() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    let internal = get(&f.ctx, f.package.as_word(), widetag::PACKAGE, INTERNAL)?;
    HashTable::from_word(internal).insert(&mut f.ctx, &f.runtime, f.name, Word::fixnum(1))?;

    assert_rejected(&f.package.unintern(&mut f.ctx, &f.runtime, f.name));
    Ok(())
}

#[test]
fn unintern_rejects_a_used_package_without_an_external_table() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    f.package.shadow(&mut f.ctx, &f.runtime, f.name)?;
    f.package
        .use_package(&mut f.ctx, &f.runtime, f.other.as_word())?;
    put(&mut f.ctx, f.other.as_word(), EXTERNAL, Word::fixnum(1))?;

    assert!(f.package.unintern(&mut f.ctx, &f.runtime, f.name).is_err());
    Ok(())
}

#[test]
fn deletion_rejects_a_corrupted_reverse_relation() -> Result<(), ObjectError> {
    let mut f = fixture()?;
    f.package
        .use_package(&mut f.ctx, &f.runtime, f.other.as_word())?;
    put(&mut f.ctx, f.other.as_word(), USED_BY, Word::fixnum(1))?;

    assert_rejected(&f.runtime.delete_package(&mut f.ctx, f.package));
    Ok(())
}
