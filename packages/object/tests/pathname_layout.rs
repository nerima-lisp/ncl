//! `EQUAL` on pathnames, including pathnames whose layout is broken.

use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, make_instance, make_simple_vector,
    make_string, pop_root, push_root, symbol_offset,
};

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

#[test]
fn a_version_symbol_without_a_name_is_an_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let package = runtime.ensure_package(&mut ctx, "KEYWORD")?;
    let package = Package::from_word(package);
    let mut newest = package.intern(&mut ctx, &runtime, "NEWEST")?.0;
    let newest_root = push_root(&mut ctx, &mut newest);
    let mut broken = package.intern(&mut ctx, &runtime, "BROKEN-VERSION")?.0;
    let broken_root = push_root(&mut ctx, &mut broken);
    let mut name = string(&mut ctx, &runtime, "PATHNAME")?;
    let name_root = push_root(&mut ctx, &mut name);
    let mut class = make_simple_vector(&mut ctx, &runtime, &[name])?;
    let class_root = push_root(&mut ctx, &mut class);

    let mut namestring = string(&mut ctx, &runtime, "a")?;
    let namestring_root = push_root(&mut ctx, &mut namestring);
    let mut latest: Word = make_instance(&mut ctx, &runtime, class, &[namestring, newest])?.into();
    let latest_root = push_root(&mut ctx, &mut latest);
    let mut unversioned: Word =
        make_instance(&mut ctx, &runtime, class, &[namestring, Word::NIL])?.into();
    let unversioned_root = push_root(&mut ctx, &mut unversioned);
    let mut damaged: Word = make_instance(&mut ctx, &runtime, class, &[namestring, broken])?.into();
    let damaged_root = push_root(&mut ctx, &mut damaged);

    assert_eq!(
        ncl_object::hash_table::pathnames_equal(&ctx, latest, unversioned),
        Ok(true)
    );
    ctx.write_object_slot(broken, symbol_offset::NAME, Word::fixnum(1))?;
    assert!(ncl_object::hash_table::pathnames_equal(&ctx, damaged, unversioned).is_err());
    assert!(ncl_object::hash_table::pathnames_equal(&ctx, unversioned, damaged).is_err());

    for root in [
        damaged_root,
        unversioned_root,
        latest_root,
        namestring_root,
        class_root,
        name_root,
        broken_root,
        newest_root,
    ] {
        assert!(pop_root(&mut ctx, root));
    }
    Ok(())
}
