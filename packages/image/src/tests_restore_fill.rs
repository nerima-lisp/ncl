#![expect(
    clippy::unwrap_used,
    reason = "test constructs a valid builtin fixture"
)]

use super::fill_objects;
use crate::ImageError;
use crate::format::ImageFile;
use crate::image_builtin_support::{BUILTIN, BUILTIN_ID, BUILTIN_NAME, image_builtin};
use crate::record::{BuiltinIdentity, Record, Ref};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, BuiltinImplementation, Function, HeapRootedWord, HeapRootedWords,
    ObjectError, Runtime, ThreadContext, Word, function_entry, function_name, function_offset,
    make_cons, make_simple_vector, make_specialized_array,
};

fn crafted_image(objects: Vec<Record>, roots: Vec<Ref>) -> Result<Vec<u8>, ImageError> {
    ImageFile {
        architecture: if cfg!(target_arch = "x86_64") {
            ncl_objfile::Architecture::X86_64
        } else {
            ncl_objfile::Architecture::Aarch64
        },
        gc_epoch: 0,
        objects,
        roots,
        code: vec![],
        features: vec![],
    }
    .to_bytes()
}

fn rejection(image: &[u8]) -> Result<Option<ImageError>, ImageError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok(crate::load(image, &runtime, &mut ctx).err())
}

fn rooted(ctx: &ThreadContext, words: &[Word]) -> Result<HeapRootedWords, ImageError> {
    Ok(HeapRootedWords::new(ctx, words)?)
}

fn immediate(word: Word) -> Ref {
    Ref::Immediate(word.bits())
}

#[test]
fn rejects_number_components_of_the_wrong_kind() -> Result<(), ImageError> {
    let one = immediate(Word::fixnum(1));
    let double = Record::DoubleFloat {
        bits: 1.5_f64.to_bits(),
    };
    let invalid = |kind, reason| Some(ImageError::InvalidRecord { kind, reason });
    for (objects, expected) in [
        (
            vec![Record::Complex {
                real: one,
                imag: Ref::Object(0),
            }],
            invalid("complex", "component is not a real number"),
        ),
        (
            vec![Record::Complex {
                real: Ref::Object(0),
                imag: one,
            }],
            invalid("complex", "component is not a real number"),
        ),
        (
            vec![Record::Ratio {
                numerator: one,
                denominator: Ref::Object(0),
            }],
            invalid("ratio", "component is not an integer"),
        ),
        (
            vec![
                Record::Ratio {
                    numerator: Ref::Object(1),
                    denominator: one,
                },
                double,
            ],
            invalid("ratio", "component is not an integer"),
        ),
        (
            vec![Record::Complex {
                real: immediate(Word::NIL),
                imag: one,
            }],
            invalid("complex", "component is not a real number"),
        ),
    ] {
        let image = crafted_image(objects, vec![Ref::Object(0)])?;
        assert_eq!(rejection(&image)?, expected);
    }
    Ok(())
}

#[test]
fn loads_pathname_keys_whose_slots_refer_back_to_them() -> Result<(), ImageError> {
    let pathname = |id| Record::Instance {
        class: Ref::Object(1),
        slots: vec![Ref::Object(id)],
    };
    for test in [HashTest::Equal, HashTest::Equalp] {
        let objects = vec![
            Record::String("PATHNAME".to_owned()),
            Record::Vector(vec![Ref::Object(0)]),
            pathname(2),
            pathname(3),
            Record::HashTable {
                test: test as u8,
                weakness: 0,
                entries: vec![
                    (Ref::Object(2), immediate(Word::fixnum(1))),
                    (Ref::Object(3), immediate(Word::fixnum(2))),
                ],
            },
        ];
        let image = crafted_image(objects, vec![Ref::Object(4)])?;
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_hash_tables::register_layouts(&runtime)?;
        let roots = crate::load(&image, &runtime, &mut ctx)?.roots;
        let table = HashTable::from_word(*roots.first().unwrap());
        assert_eq!(table.count(&ctx)?, 1, "{test:?}");
    }
    Ok(())
}

#[test]
fn rejects_references_that_name_no_restored_object() -> Result<(), ImageError> {
    let pointer = Ref::Immediate(0x1000_0007);
    let bad_immediate = Some(ImageError::InvalidLayout {
        field: "immediate reference",
    });
    for (objects, root, expected) in [
        (vec![], pointer, bad_immediate.clone()),
        (
            vec![Record::Vector(vec![pointer])],
            Ref::Object(0),
            bad_immediate.clone(),
        ),
        (
            vec![Record::SpecializedArray {
                element_type: 8,
                elements: vec![0x1000_0007],
            }],
            Ref::Object(0),
            bad_immediate,
        ),
        (
            vec![Record::SpecializedArray {
                element_type: 0,
                elements: vec![],
            }],
            Ref::Object(0),
            Some(ImageError::InvalidLayout {
                field: "array element type",
            }),
        ),
        (
            vec![],
            Ref::Object(0),
            Some(ImageError::InvalidLayout {
                field: "object reference",
            }),
        ),
    ] {
        let image = crafted_image(objects, vec![root])?;
        assert_eq!(rejection(&image)?, expected);
    }
    Ok(())
}

#[test]
fn rejects_payload_bytes_that_no_count_covers() -> Result<(), ImageError> {
    let mut image = crafted_image(vec![], vec![immediate(Word::NIL)])?;
    image[20] = 0;
    assert_eq!(
        rejection(&image)?,
        Some(ImageError::InvalidLayout {
            field: "payload size",
        })
    );
    let mut image = crafted_image(vec![], vec![])?;
    image.push(0);
    assert_eq!(
        rejection(&image)?,
        Some(ImageError::InvalidLayout {
            field: "payload size",
        })
    );
    Ok(())
}

#[test]
fn rejects_unknown_flag_bytes() -> Result<(), ImageError> {
    let nil = immediate(Word::NIL);
    for (record, space) in [
        (
            Record::Function {
                closure: false,
                entry: 0,
                name: nil,
                lambda_list: nil,
                code: nil,
                captures: vec![],
                builtin: None,
            },
            "closure flag",
        ),
        (
            Record::Bignum {
                negative: false,
                limbs: vec![1],
            },
            "bignum sign",
        ),
    ] {
        let mut image = crafted_image(vec![record], vec![])?;
        image[65] = 2;
        assert_eq!(
            rejection(&image)?,
            Some(ImageError::UnknownTag { space, tag: 2 })
        );
    }
    Ok(())
}

#[test]
fn builtin_fill_skips_registered_object_even_without_descriptor_lookup() -> Result<(), ImageError> {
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
    let roots = rooted(&ctx, &[function_word])?;
    fill_objects(&runtime, &mut ctx, &records, roots.as_slice())?;

    assert_eq!(
        function_entry(&ctx, Function::from_word(function_word)).unwrap(),
        original_entry
    );
    Ok(())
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
            fill_objects(&runtime, &mut ctx, &records, std::slice::from_ref(&table)),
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
        let roots = rooted(&ctx, &[table.get(), cons.get()]).unwrap();
        assert_eq!(
            fill_objects(&runtime, &mut ctx, &records, roots.as_slice()),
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
    let roots = rooted(&ctx, &[table.get(), vector.get()]).unwrap();
    assert_eq!(
        fill_objects(&runtime, &mut ctx, &records, roots.as_slice()),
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
    let result = fill_objects(&runtime, &mut ctx, &records, std::slice::from_ref(&table));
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
    fill_objects(&runtime, &mut ctx, &records, std::slice::from_ref(&table)).unwrap();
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
    let roots = rooted(&ctx, &[table.get(), bits.get()]).unwrap();
    assert_eq!(
        fill_objects(&runtime, &mut ctx, &records, roots.as_slice()),
        Err(ImageError::Object(ObjectError::TypeError))
    );
    assert_eq!(HashTable::from_word(table.get()).count(&ctx).unwrap(), 0);
}

#[test]
fn rejects_references_in_a_builtin_record_that_name_no_restored_object() -> Result<(), ImageError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let function = runtime.register_builtin(
        &mut ctx,
        BUILTIN_ID,
        BuiltinImplementation::direct(BUILTIN, image_builtin),
    )?;
    let nil = immediate(Word::NIL);
    let missing = Ref::Object(1);
    for (name, lambda_list, code) in [
        (missing, nil, nil),
        (nil, missing, nil),
        (nil, nil, missing),
    ] {
        let records = [Record::Function {
            closure: false,
            entry: 0,
            name,
            lambda_list,
            code,
            captures: vec![],
            builtin: Some(BuiltinIdentity {
                package: "NCL-TEST".to_owned(),
                name: BUILTIN_NAME.to_owned(),
            }),
        }];
        let roots = rooted(&ctx, &[function.as_word()])?;
        assert_eq!(
            fill_objects(&runtime, &mut ctx, &records, roots.as_slice()),
            Err(ImageError::InvalidLayout {
                field: "object reference"
            })
        );
    }
    Ok(())
}

#[test]
fn rejects_captures_on_a_function_that_is_not_a_closure() -> Result<(), ImageError> {
    let nil = immediate(Word::NIL);
    for count in [1, 2] {
        let record = Record::Function {
            closure: false,
            entry: 0,
            name: nil,
            lambda_list: nil,
            code: nil,
            captures: vec![nil; count],
            builtin: None,
        };
        let image = crafted_image(vec![record], vec![Ref::Object(0)])?;
        assert_eq!(
            rejection(&image)?,
            Some(ImageError::InvalidRecord {
                kind: "function",
                reason: "captures on a function that is not a closure",
            }),
            "{count} captures"
        );
    }
    Ok(())
}
