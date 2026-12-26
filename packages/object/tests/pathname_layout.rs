//! `EQUAL` on pathnames, including pathnames whose layout or version is broken.

use ncl_object::hash_table::{HashTable, HashTest, Weakness, pathname_slots, pathnames_equal};
use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, allocate, instance_offset,
    make_instance, make_simple_vector, make_string, widetag,
};

fn pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class_name: &str,
    slots: &[Word],
) -> Result<HeapRootedWord, ObjectError> {
    let name = make_string(ctx, runtime, &class_name.chars().collect::<Vec<_>>())?;
    let name = HeapRootedWord::new(ctx, name)?;
    let class = make_simple_vector(ctx, runtime, &[name.get()])?;
    let class = HeapRootedWord::new(ctx, class)?;
    let instance = make_instance(ctx, runtime, class.get(), slots)?;
    HeapRootedWord::new(ctx, instance.into())
}

#[test]
fn a_broken_slot_vector_is_reported_from_either_side() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let valid = pathname(&mut ctx, &runtime, "PATHNAME", &[Word::NIL])?;
    let other = pathname(&mut ctx, &runtime, "STREAM", &[Word::NIL])?;
    let broken = pathname(&mut ctx, &runtime, "PATHNAME", &[Word::NIL])?;
    ctx.write_object_slot(broken.get(), instance_offset::SLOT_VECTOR, Word::fixnum(1))?;
    assert_eq!(pathnames_equal(&ctx, valid.get(), other.get()), Ok(false));
    assert_eq!(pathnames_equal(&ctx, valid.get(), Word::NIL), Ok(false));
    assert!(pathnames_equal(&ctx, broken.get(), valid.get()).is_err());
    assert!(pathnames_equal(&ctx, valid.get(), broken.get()).is_err());
    Ok(())
}

#[test]
fn a_version_symbol_without_a_name_is_reported() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    // A symbol header whose payload ends before the name slot.
    let version = allocate(&mut ctx, &runtime, widetag::SYMBOL, 1)?;
    let version = HeapRootedWord::new(&ctx, version)?;
    let left = pathname(&mut ctx, &runtime, "PATHNAME", &[Word::NIL, version.get()])?;
    let right = pathname(&mut ctx, &runtime, "PATHNAME", &[Word::NIL, version.get()])?;
    assert!(pathname_slots(&ctx, left.get()).is_err());
    assert!(pathnames_equal(&ctx, left.get(), right.get()).is_err());
    for test in [HashTest::Equal, HashTest::Equalp] {
        let table = HashTable::new(&mut ctx, &runtime, test, Weakness::None)?;
        assert!(
            table
                .insert(&mut ctx, &runtime, left.get(), Word::NIL)
                .is_err()
        );
    }
    Ok(())
}
