//! A minor collection decides about the entries of an old weak table that only
//! an old object refers to.

use ncl_hash_tables::{HashTable, HashTest, Weakness};
use ncl_object::{ObjectError, RootSlot, Runtime, ThreadContext, Word, make_cons};

type TestResult = Result<(), ObjectError>;

/// Run a callback with a new cons that holds `number` rooted.
fn with_cons<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    number: i64,
    f: impl FnOnce(&mut ThreadContext, RootSlot<'_>) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let mut cons = make_cons(ctx, runtime, Word::fixnum(number), Word::NIL)?;
    ncl_object::with_root(ctx, &mut cons, f)
}

/// What a minor collection leaves of two entries whose keys and values are young
/// while their table is old: the count of the table, and the first word of the
/// value found under the key that stays held.
///
/// With `survive_one`, everything is held through an earlier minor collection,
/// after which only the entry vector still refers to younger objects.
fn entries_after_a_minor_collection(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    weakness: Weakness,
    survive_one: bool,
) -> Result<(usize, Option<Word>), ObjectError> {
    let table = HashTable::new(ctx, runtime, HashTest::Eq, weakness)?.as_word();
    let mut holder = make_cons(ctx, runtime, table, Word::NIL)?;
    ncl_object::with_root(ctx, &mut holder, |ctx, holder| {
        for _ in 0..3 {
            ctx.collect(false)?;
        }
        with_cons(ctx, runtime, 1, |ctx, held| {
            with_cons(ctx, runtime, 2, |ctx, released| {
                with_cons(ctx, runtime, 10, |ctx, ten| {
                    with_cons(ctx, runtime, 20, |ctx, twenty| {
                        for (key, value) in [(held, ten), (released, twenty)] {
                            let table = ncl_object::car(ctx, holder.get())?;
                            let table = HashTable::from_word(table);
                            table.insert(ctx, runtime, key.get(), value.get())?;
                        }
                        if survive_one {
                            ctx.collect(false)?;
                        }
                        Ok(())
                    })
                })
            })?;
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
        for survive_one in [false, true] {
            let left = entries_after_a_minor_collection(ctx, &runtime, weakness, survive_one)?;
            assert_eq!(left, expected, "{weakness:?}, survive_one: {survive_one}");
        }
    }
    Ok(())
}

/// The old entry vector a table leaves behind must not name addresses that a
/// later object can take.
#[test]
fn a_resized_old_weak_table_leaves_no_stale_words_under_strict_forwarding() -> TestResult {
    let runtime = Runtime::new()?;
    ncl_hash_tables::register_layouts(&runtime)?;
    let mut context = ThreadContext::new();
    let ctx = &mut context;
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    ctx.thread_access().set_conservative_scan_for_test(false);
    let mut table = HashTable::new(ctx, &runtime, HashTest::Eq, Weakness::Key)?.as_word();
    ncl_object::with_root(ctx, &mut table, |ctx, table| {
        for _ in 0..3 {
            ctx.collect(false)?;
        }
        for number in 0..200 {
            let key = Word::fixnum(number);
            HashTable::from_word(table.get()).insert(ctx, &runtime, key, key)?;
        }
        let mut young = Word::NIL;
        for _ in 0..4 {
            for number in 0..5_000 {
                young = make_cons(ctx, &runtime, Word::fixnum(number), young)?;
            }
            ncl_object::with_root(ctx, &mut young, |ctx, _| ctx.collect(false))?;
        }
        assert_eq!(HashTable::from_word(table.get()).count(ctx)?, 200);
        Ok(())
    })
}
