//! Reject malformed bit-vector keys in serialized images.

use ncl_image::{ImageError, load, save};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word,
    make_specialized_array,
};

#[test]
fn image_with_a_non_bit_table_key_is_rejected() -> Result<(), ImageError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_hash_tables::register_layouts(&runtime)?;
    let bits = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(0)],
    )?;
    let bits = HeapRootedWord::new(&ctx, bits)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, bits.get(), Word::fixnum(42))?;
    let mut image = save(&runtime, &mut ctx, &[table.get()], &[])?;

    let restored = Runtime::new()?;
    let mut other = ThreadContext::new();
    other.register(&restored)?;
    ncl_hash_tables::register_layouts(&restored)?;
    let roots = load(&image, &restored, &mut other)?.roots;
    assert_eq!(roots.len(), 1);
    let table = HeapRootedWord::new(
        &other,
        *roots.first().ok_or(ImageError::InvalidLayout {
            field: "table root",
        })?,
    )?;
    let probe = make_specialized_array(
        &mut other,
        &restored,
        ArrayElementType::Bit,
        &[Word::fixnum(0)],
    )?;
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut other, probe)?,
        Some(Word::fixnum(42))
    );

    let mut record = vec![5, 1, 1, 0, 0, 0];
    record.extend_from_slice(&Word::fixnum(0).bits().to_le_bytes());
    let positions: Vec<usize> = image
        .windows(record.len())
        .enumerate()
        .filter_map(|(index, bytes)| (bytes == record).then_some(index))
        .collect();
    let [position] = positions.as_slice() else {
        return Err(ImageError::InvalidLayout {
            field: "bit-vector record",
        });
    };
    let start = position + 6;
    let slot = image
        .get_mut(start..start + 8)
        .ok_or(ImageError::InvalidLayout {
            field: "bit-vector element",
        })?;
    slot.copy_from_slice(&Word::fixnum(2).bits().to_le_bytes());
    assert!(matches!(
        load(&image, &restored, &mut other),
        Err(ImageError::Object(ObjectError::TypeError))
    ));
    Ok(())
}
