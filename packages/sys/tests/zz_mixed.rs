use ncl_sys::{
    Heap, HeapConfig, StorageCondition, Thread, TypeTag, Word, alloc, alloc_cons, poll_safepoint,
    register_thread, unregister_thread,
};
use std::cell::Cell;

const CONSES_PER_MEBIBYTE: usize = 1024 * 1024 / 16;

fn large(thread: &mut Thread, heap: &Heap) -> Result<Word, StorageCondition> {
    alloc(thread, heap, TypeTag { widetag: 0x55 }, 1024)
}

fn churn(
    large_objects: usize,
    dense_mebibytes: usize,
    large_every: usize,
) -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    register_thread(&heap, &mut thread)?;
    let dense = Cell::new(Word::NIL);
    let dense_token = thread.push_root_cell(&dense);
    let kept = Cell::new(Word::NIL);
    let kept_token = thread.push_root_cell(&kept);

    let dense_count = dense_mebibytes * CONSES_PER_MEBIBYTE;
    let total = dense_count + 32 * CONSES_PER_MEBIBYTE;
    let built = (0..large_objects).try_for_each(|_| {
        let object = large(&mut thread, &heap)?;
        dense.set(alloc_cons(&mut thread, &heap, object, dense.get())?);
        poll_safepoint(&mut thread);
        Ok(())
    });
    let result = built.and_then(|()| {
        (0..total).try_for_each(|index| {
            let list = if index < dense_count { &dense } else { &kept };
            let keep = index < dense_count || index % 256 == 0;
            let tail = if keep { list.get() } else { Word::NIL };
            let cons = alloc_cons(&mut thread, &heap, Word::NIL, tail)?;
            if keep {
                list.set(cons);
            }
            if index % large_every == 0 {
                large(&mut thread, &heap)?;
            }
            poll_safepoint(&mut thread);
            Ok(())
        })
    });

    assert!(thread.pop_root(kept_token));
    assert!(thread.pop_root(dense_token));
    unregister_thread(&thread);
    result
}

#[test]
fn mixed_row() {
    let row = std::env::var("MIXED_ROW").unwrap();
    let values: Vec<usize> = row.split(',').map(|part| part.parse().unwrap()).collect();
    let started = std::time::Instant::now();
    let result = churn(values[0], values[1], values[2]);
    println!(
        "RESULT {row} {result:?} {:.1}s",
        started.elapsed().as_secs_f32()
    );
}
