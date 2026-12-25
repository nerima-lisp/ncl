//! A minor collection decides about the entries of an old weak table that only
//! an old object refers to.

use ncl_hash_tables::{HashTable, HashTest, Weakness};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_cons};

type TestResult = Result<(), ObjectError>;

/// What one minor collection leaves of two young entries: the count of the
/// table, and the first word of the value found under the key that stays held.
fn entries_after_a_minor_collection(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    weakness: Weakness,
) -> Result<(usize, Option<Word>), ObjectError> {
    let table = HashTable::new(ctx, runtime, HashTest::Eq, weakness)?.as_word();
    let holder = make_cons(ctx, runtime, table, Word::NIL)?;
    ncl_object::with_roots(ctx, &[holder, Word::NIL], |ctx, roots| {
        let [holder, _] = roots else {
            return Err(ObjectError::Layout);
        };
        for _ in 0..3 {
            ctx.collect(false)?;
        }
        let held = make_cons(ctx, runtime, Word::fixnum(1), Word::NIL)?;
        ncl_object::with_roots(ctx, &[held], |ctx, roots| {
            let [held] = roots else {
                return Err(ObjectError::Layout);
            };
            for (key, number) in [(Some(held), 10), (None, 20)] {
                let value = make_cons(ctx, runtime, Word::fixnum(number), Word::NIL)?;
                ncl_object::with_roots(ctx, &[value], |ctx, roots| {
                    let [value] = roots else {
                        return Err(ObjectError::Layout);
                    };
                    let key = match key {
                        Some(key) => key.get(),
                        None => make_cons(ctx, runtime, Word::fixnum(2), Word::NIL)?,
                    };
                    let table = ncl_object::car(ctx, holder.get())?;
                    HashTable::from_word(table).insert(ctx, runtime, key, value.get())
                })?;
            }
            ctx.collect(false)?;
            let table = HashTable::from_word(ncl_object::car(ctx, holder.get())?);
            let count = table.count(ctx)?;
            let value = table.get(ctx, held.get())?;
            let number = value.map(|value| ncl_object::car(ctx, value)).transpose()?;
            Ok((count, number))
        })
    })
}

#[test]
fn a_minor_collection_clears_old_weak_tables_under_strict_forwarding() -> TestResult {
    let runtime = Runtime::new()?;
    ncl_hash_tables::register_layouts(&runtime)?;
    let mut context = ThreadContext::new();
    let ctx = &mut context;
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    ctx.thread_access().set_conservative_scan_for_test(false);
    let ten = Some(Word::fixnum(10));
    for (weakness, expected) in [
        (Weakness::None, (2, ten)),
        (Weakness::Key, (1, ten)),
        (Weakness::Value, (0, None)),
        (Weakness::KeyAndValue, (0, None)),
        (Weakness::KeyOrValue, (1, ten)),
    ] {
        let left = entries_after_a_minor_collection(ctx, &runtime, weakness)?;
        assert_eq!(left, expected, "{weakness:?}");
    }
    Ok(())
}
