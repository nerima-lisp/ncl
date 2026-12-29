#![expect(
    clippy::unwrap_used,
    reason = "test constructs a valid builtin fixture"
)]

use super::fill_objects;
use crate::ImageError;
use crate::image_builtin_support::{BUILTIN, BUILTIN_ID, BUILTIN_NAME, image_builtin};
use crate::record::{BuiltinIdentity, Record, Ref};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, BuiltinImplementation, Function, HeapRootedWord, ObjectError, Runtime,
    ThreadContext, Word, function_entry, function_name, function_offset, make_cons,
    make_simple_vector, make_specialized_array,
};

#[test]
fn builtin_fill_skips_registered_object_even_without_descriptor_lookup() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let original_entry = 0x1234_5678;
    let function = runtime
        .register_builtin(
            &mut ctx,
            BUILTIN_ID,
            BuiltinImplementation::direct(BUILTIN, image_builtin).with_entry(original_entry),
        )
        .unwrap();
    let function_word = function.as_word();
    let name = function_name(&ctx, Function::from_word(function_word)).unwrap();
    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, name, "NCL-TEST", BUILTIN_NAME),
        Some(function)
    );

    assert!(ctx.thread_access().write_object_word(
        function_word,
        function_offset::BUILTIN_INDEX,
        Word::fixnum(-1),
    ));
    assert_eq!(runtime.builtin_descriptor(&ctx, function), None);

    let records = [Record::Function {
        closure: false,
        entry: 0,
        name: Ref::Immediate(Word::NIL.bits()),
        lambda_list: Ref::Immediate(Word::NIL.bits()),
        code: Ref::Immediate(Word::NIL.bits()),
        captures: Vec::new(),
        builtin: Some(BuiltinIdentity {
            package: "NCL-TEST".to_owned(),
            name: BUILTIN_NAME.to_owned(),
        }),
    }];
    fill_objects(&runtime, &mut ctx, &records, &[function_word]).unwrap();

    assert_eq!(
        function_entry(&ctx, Function::from_word(function_word)).unwrap(),
        original_entry
    );
}

#[test]
fn hash_table_rejects_missing_key_and_value_references() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None).unwrap();
    let table = HeapRootedWord::new(&ctx, table.as_word()).unwrap();
    let valid = Ref::Immediate(Word::fixnum(42).bits());
    let missing = Ref::Object(1);
    for (key, value) in [(missing, valid), (valid, missing)] {
        let records = [Record::HashTable {
            test: 3,
            weakness: 0,
            entries: vec![(key, value)],
        }];
        assert_eq!(
            fill_objects(&runtime, &mut ctx, &records, &[table.get()]),
            Err(ImageError::InvalidLayout {
                field: "object reference"
            })
        );
        assert_eq!(HashTable::from_word(table.get()).count(&ctx).unwrap(), 0);
    }
}

#[test]
fn hash_table_does_not_insert_partially_restored_keys() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None).unwrap();
    let table = HeapRootedWord::new(&ctx, table.as_word()).unwrap();
    let cons = make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL).unwrap();
    let cons = HeapRootedWord::new(&ctx, cons).unwrap();
    let valid = Ref::Immediate(Word::NIL.bits());
    let missing = Ref::Object(2);
    for (car, cdr) in [(missing, valid), (valid, missing)] {
        let records = [
            Record::HashTable {
                test: 3,
                weakness: 0,
                entries: vec![(Ref::Object(1), valid)],
            },
            Record::Cons { car, cdr },
        ];
        assert_eq!(
            fill_objects(&runtime, &mut ctx, &records, &[table.get(), cons.get()]),
            Err(ImageError::InvalidLayout {
                field: "object reference"
            })
        );
        assert_eq!(HashTable::from_word(table.get()).count(&ctx).unwrap(), 0);
    }
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::NIL]).unwrap();
    let vector = HeapRootedWord::new(&ctx, vector).unwrap();
    let records = [
        Record::HashTable {
            test: 3,
            weakness: 0,
            entries: vec![(Ref::Object(1), valid)],
        },
        Record::Vector(vec![missing]),
    ];
    assert_eq!(
        fill_objects(&runtime, &mut ctx, &records, &[table.get(), vector.get()]),
        Err(ImageError::InvalidLayout {
            field: "object reference"
        })
    );
    assert_eq!(HashTable::from_word(table.get()).count(&ctx).unwrap(), 0);
}

#[test]
fn hash_table_restore_propagates_allocation_failure_and_can_retry() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None).unwrap();
    let table = HeapRootedWord::new(&ctx, table.as_word()).unwrap();
    let entries = (0..16)
        .map(|n| {
            (
                Ref::Immediate(Word::fixnum(n).bits()),
                Ref::Immediate(Word::fixnum(n + 100).bits()),
            )
        })
        .collect();
    let records = [Record::HashTable {
        test: 3,
        weakness: 0,
        entries,
    }];
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .unwrap();
    let result = fill_objects(&runtime, &mut ctx, &records, &[table.get()]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    assert_eq!(
        result,
        Err(ImageError::Object(ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded
        )))
    );
    assert!(HashTable::from_word(table.get()).count(&ctx).unwrap() < 16);
    fill_objects(&runtime, &mut ctx, &records, &[table.get()]).unwrap();
    for n in 0..16 {
        assert_eq!(
            HashTable::from_word(table.get())
                .get(&mut ctx, Word::fixnum(n))
                .unwrap(),
            Some(Word::fixnum(n + 100))
        );
    }
}

#[test]
fn hash_table_does_not_insert_an_invalid_bit_vector_key() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None).unwrap();
    let table = HeapRootedWord::new(&ctx, table.as_word()).unwrap();
    let bits = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(0)],
    )
    .unwrap();
    let bits = HeapRootedWord::new(&ctx, bits).unwrap();
    let records = [
        Record::HashTable {
            test: 3,
            weakness: 0,
            entries: vec![(Ref::Object(1), Ref::Immediate(Word::NIL.bits()))],
        },
        Record::SpecializedArray {
            element_type: 1,
            elements: vec![Word::fixnum(2).bits()],
        },
    ];
    assert_eq!(
        fill_objects(&runtime, &mut ctx, &records, &[table.get(), bits.get()]),
        Err(ImageError::Object(ObjectError::TypeError))
    );
    assert_eq!(HashTable::from_word(table.get()).count(&ctx).unwrap(), 0);
}
