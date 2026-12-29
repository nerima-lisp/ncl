//! Regression tests for cyclic EQUAL hash keys.

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, make_cons, rplaca, rplacd};
use ncl_sys::Word;

#[test]
fn equal_cyclic_cons_keys() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    for car_cycle in [false, true] {
        let table = HashTable::new(&mut ctx, &runtime, HashTest::Equal, Weakness::None)?;
        let table = HeapRootedWord::new(&ctx, table.as_word())?;
        let make_cycle = |ctx: &mut ThreadContext| -> Result<HeapRootedWord, ObjectError> {
            let key = make_cons(ctx, &runtime, Word::fixnum(1000), Word::fixnum(1000))?;
            let key = HeapRootedWord::new(ctx, key)?;
            if car_cycle {
                rplaca(ctx, key.get(), key.get())?;
            } else {
                rplacd(ctx, key.get(), key.get())?;
            }
            Ok(key)
        };
        let first = make_cycle(&mut ctx)?;
        let second = make_cycle(&mut ctx)?;
        HashTable::from_word(table.get()).insert(
            &mut ctx,
            &runtime,
            first.get(),
            Word::fixnum(1),
        )?;
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, second.get())?,
            Some(Word::fixnum(1))
        );
        HashTable::from_word(table.get()).insert(
            &mut ctx,
            &runtime,
            second.get(),
            Word::fixnum(2),
        )?;
        assert_eq!(HashTable::from_word(table.get()).count(&ctx)?, 1);
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, first.get())?,
            Some(Word::fixnum(2))
        );
    }
    Ok(())
}

#[test]
fn equal_long_lists_differ_after_threshold() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equal, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    let make_list = |ctx: &mut ThreadContext, end: i64| -> Result<HeapRootedWord, ObjectError> {
        let mut list = Word::fixnum(end);
        for _ in 0..100 {
            list = make_cons(ctx, &runtime, Word::fixnum(1), list)?;
        }
        HeapRootedWord::new(ctx, list)
    };
    let first = make_list(&mut ctx, 1)?;
    let second = make_list(&mut ctx, 2)?;
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, first.get(), Word::TRUE)?;
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut ctx, second.get())?,
        None
    );
    Ok(())
}
