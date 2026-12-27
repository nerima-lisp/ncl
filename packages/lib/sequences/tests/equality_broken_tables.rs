//! `EQUALP` on a hash table whose layout is broken is an error.

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};

/// The payload words that hold the test and the entry count of a hash table.
const TEST_SLOT: usize = 0;
const COUNT_SLOT: usize = 2;

fn table(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<HeapRootedWord, ObjectError> {
    let table = HashTable::new(ctx, runtime, HashTest::Eql, Weakness::None)?;
    HeapRootedWord::new(ctx, table.as_word())
}

#[test]
fn a_broken_test_or_count_is_reported_from_either_side() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let equalp = runtime
        .function(&mut ctx, "COMMON-LISP", "EQUALP")
        .ok_or(ObjectError::UndefinedFunction)?;
    let equalp = HeapRootedWord::new(&ctx, equalp)?;

    for slot in [TEST_SLOT, COUNT_SLOT] {
        let valid = table(&mut ctx, &runtime)?;
        let broken = table(&mut ctx, &runtime)?;
        ctx.write_object_slot(broken.get(), slot, Word::NIL)?;
        for (left, right) in [(&valid, &broken), (&broken, &valid)] {
            let function = FunctionObject::try_from(equalp.get())?;
            let result = runtime.call_builtin(&mut ctx, function, &[left.get(), right.get()]);
            assert!(result.is_err(), "slot {slot} answered {result:?}");
        }
    }
    Ok(())
}
