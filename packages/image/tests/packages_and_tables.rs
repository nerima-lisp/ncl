//! Save and load of packages, uninterned symbols, and every kind of hash table.

use ncl_hash_tables::{HashTable, HashTest, Weakness};
use ncl_image::{ImageError, load, save};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, car,
    make_bignum_from_i128, make_cons, make_double, make_instance, make_simple_vector,
    make_specialized_array, make_string, make_symbol, simple_vector_ref, simple_vector_set,
    string_length, string_ref, symbol_name, symbol_package,
};
use ncl_packages::PackageOperations;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_hash_tables::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn text(ctx: &ThreadContext, string: Word) -> Result<String, ObjectError> {
    (0..string_length(ctx, string)?)
        .map(|index| string_ref(ctx, string, index))
        .collect()
}

/// A package with a nickname, an uninterned symbol, and one object of each
/// kind whose restoration allocates more than its own record.
fn build(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Vec<HeapRootedWord>, ObjectError> {
    let package = runtime.ensure_package(ctx, "IMAGE-PACKAGE")?;
    let package = HeapRootedWord::new(ctx, package)?;
    let nickname = string(ctx, runtime, "IMAGE-NICKNAME")?;
    Package::from_word(package.get()).add_nickname(ctx, runtime, nickname)?;
    let name = string(ctx, runtime, "LOOSE")?;
    let symbol = make_symbol(ctx, runtime, name)?;
    let mut roots = vec![package, HeapRootedWord::new(ctx, symbol)?];
    let table = HashTable::new(ctx, runtime, HashTest::Equal, Weakness::None)?;
    table.insert(ctx, runtime, Word::fixnum(1), Word::fixnum(2))?;
    roots.push(HeapRootedWord::new(ctx, table.as_word())?);
    let instance = make_instance(ctx, runtime, Word::fixnum(1), &[Word::fixnum(8)])?.as_word();
    roots.push(HeapRootedWord::new(ctx, instance)?);
    let bits = [Word::fixnum(1), Word::fixnum(0)];
    let bits = make_specialized_array(ctx, runtime, ArrayElementType::Bit, &bits)?;
    roots.push(HeapRootedWord::new(ctx, bits)?);
    let bignum = make_bignum_from_i128(ctx, runtime, i128::from(u64::MAX))?.as_word();
    roots.push(HeapRootedWord::new(ctx, bignum)?);
    let double = make_double(ctx, runtime, 1.5)?.as_word();
    roots.push(HeapRootedWord::new(ctx, double)?);
    let cons = make_cons(ctx, runtime, Word::fixnum(1), Word::NIL)?;
    roots.push(HeapRootedWord::new(ctx, cons)?);
    Ok(roots)
}

fn image() -> Result<Vec<u8>, ImageError> {
    let (runtime, mut ctx) = setup()?;
    let roots = build(&mut ctx, &runtime)?;
    let roots: Vec<Word> = roots.iter().map(HeapRootedWord::get).collect();
    save(&runtime, &mut ctx, &roots, &[])
}

#[test]
fn a_package_keeps_its_nickname_and_a_loose_symbol_stays_loose() -> Result<(), ImageError> {
    let image = image()?;
    let (runtime, mut ctx) = setup()?;
    let roots = load(&image, &runtime, &mut ctx)?.roots;
    let [package, symbol, ..] = roots.as_slice() else {
        return Err(ImageError::Object(ObjectError::Layout));
    };
    assert_eq!(runtime.find_package(&ctx, "IMAGE-PACKAGE"), Some(*package));
    let nicknames = Package::from_word(*package).nicknames(&ctx)?;
    assert_eq!(text(&ctx, car(&ctx, nicknames)?)?, "IMAGE-NICKNAME");
    assert_eq!(symbol_package(&ctx, *symbol)?, Word::NIL);
    assert_eq!(text(&ctx, symbol_name(&ctx, *symbol)?)?, "LOOSE");
    Ok(())
}

#[test]
fn every_test_and_weakness_of_a_hash_table_survives() -> Result<(), ImageError> {
    let tests = [
        HashTest::Eq,
        HashTest::Eql,
        HashTest::Equal,
        HashTest::Equalp,
    ];
    let kinds = [
        Weakness::None,
        Weakness::Key,
        Weakness::Value,
        Weakness::KeyAndValue,
        Weakness::KeyOrValue,
    ];
    for test in tests {
        for weakness in kinds {
            let (runtime, mut ctx) = setup()?;
            let table = HashTable::new(&mut ctx, &runtime, test, weakness)?;
            table.insert(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))?;
            let image = save(&runtime, &mut ctx, &[table.as_word()], &[])?;

            let (runtime, mut ctx) = setup()?;
            let roots = load(&image, &runtime, &mut ctx)?.roots;
            let [table] = roots.as_slice() else {
                return Err(ImageError::Object(ObjectError::Layout));
            };
            let table = HashTable::from_word(*table);
            assert_eq!(table.test(&ctx), Ok(test));
            assert_eq!(table.weakness(&ctx), Ok(weakness));
            let value = table.get(&mut ctx, Word::fixnum(1));
            assert_eq!(value, Ok(Some(Word::fixnum(2))));
        }
    }
    Ok(())
}

#[test]
fn object_keys_and_values_survive_table_restoration() -> Result<(), ImageError> {
    for (test, weakness) in [
        (HashTest::Eq, Weakness::None),
        (HashTest::Eql, Weakness::None),
        (HashTest::Eq, Weakness::Key),
        (HashTest::Eq, Weakness::Value),
        (HashTest::Eq, Weakness::KeyAndValue),
        (HashTest::Eq, Weakness::KeyOrValue),
    ] {
        let (runtime, mut ctx) = setup()?;
        let key = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)])?;
        let key = HeapRootedWord::new(&ctx, key)?;
        let value = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(2)])?;
        let value = HeapRootedWord::new(&ctx, value)?;
        let table = HashTable::new(&mut ctx, &runtime, test, weakness)?;
        let table = HeapRootedWord::new(&ctx, table.as_word())?;
        HashTable::from_word(table.get()).insert(&mut ctx, &runtime, key.get(), value.get())?;
        let image = save(
            &runtime,
            &mut ctx,
            &[table.get(), key.get(), value.get()],
            &[],
        )?;

        let (runtime, mut ctx) = setup()?;
        let roots = load(&image, &runtime, &mut ctx)?.roots;
        let [table, key, value] = roots.as_slice() else {
            return Err(ImageError::Object(ObjectError::Layout));
        };
        assert_eq!(
            HashTable::from_word(*table).get(&mut ctx, *key)?,
            Some(*value),
            "{test:?} {weakness:?}"
        );
        assert_eq!(simple_vector_ref(&ctx, *key, 0)?, Word::fixnum(1));
        assert_eq!(simple_vector_ref(&ctx, *value, 0)?, Word::fixnum(2));
    }
    Ok(())
}

#[test]
fn restored_equalp_table_finds_equivalent_array_keys() -> Result<(), ImageError> {
    let (runtime, mut ctx) = setup()?;
    let key = make_simple_vector(&mut ctx, &runtime, &[Word::character(u32::from('A'))])?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    table.insert(&mut ctx, &runtime, key, Word::fixnum(42))?;
    let image = save(&runtime, &mut ctx, &[table.as_word()], &[])?;
    let (runtime, mut ctx) = setup()?;
    let roots = load(&image, &runtime, &mut ctx)?.roots;
    let [table] = roots.as_slice() else {
        return Err(ImageError::Object(ObjectError::Layout));
    };
    let probe = string(&mut ctx, &runtime, "a")?;
    assert_eq!(
        HashTable::from_word(*table).get(&mut ctx, probe)?,
        Some(Word::fixnum(42))
    );
    Ok(())
}

#[test]
fn cyclic_vectors_survive_image_round_trip() -> Result<(), ImageError> {
    let (runtime, mut ctx) = setup()?;
    let first = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let first = HeapRootedWord::new(&ctx, first)?;
    let second = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let second = HeapRootedWord::new(&ctx, second)?;
    simple_vector_set(&mut ctx, first.get(), 0, second.get())?;
    simple_vector_set(&mut ctx, second.get(), 0, first.get())?;
    let image = save(&runtime, &mut ctx, &[first.get()], &[])?;
    let (runtime, mut ctx) = setup()?;
    let roots = load(&image, &runtime, &mut ctx)?.roots;
    let [first] = roots.as_slice() else {
        return Err(ImageError::Object(ObjectError::Layout));
    };
    let second = simple_vector_ref(&ctx, *first, 0)?;
    assert_ne!(*first, second);
    assert_eq!(simple_vector_ref(&ctx, second, 0)?, *first);
    Ok(())
}

#[test]
fn truncated_and_corrupt_image_files_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let (runtime, mut ctx) = setup()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(42)])?;
    let image = save(&runtime, &mut ctx, &[vector], &[])?;
    let path = std::env::temp_dir().join(format!("ncl-image-corrupt-{}", std::process::id()));
    std::fs::write(&path, &image)?;
    let (runtime, mut ctx) = setup()?;
    load(&std::fs::read(&path)?, &runtime, &mut ctx)?;
    for end in 0..image.len() {
        std::fs::write(&path, &image[..end])?;
        let result = load(&std::fs::read(&path)?, &runtime, &mut ctx);
        assert!(
            matches!(result, Err(ImageError::Truncated { .. })),
            "truncation at {end}: {result:?}"
        );
    }
    let mut corrupt = image;
    corrupt[64] = 255;
    std::fs::write(&path, corrupt)?;
    let result = load(&std::fs::read(&path)?, &runtime, &mut ctx);
    assert!(
        matches!(
            result,
            Err(ImageError::UnknownTag {
                space: "object kind",
                tag: 255
            })
        ),
        "corrupt object tag: {result:?}"
    );
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn image_format_known_limitation_does_not_detect_changed_immediate_number() -> Result<(), ImageError>
{
    let (runtime, mut ctx) = setup()?;
    let mut image = save(&runtime, &mut ctx, &[Word::fixnum(42)], &[])?;
    assert_eq!(image[64], 0);
    assert_eq!(&image[65..73], &Word::fixnum(42).bits().to_le_bytes());
    image[65..73].copy_from_slice(&Word::fixnum(43).bits().to_le_bytes());
    let (runtime, mut ctx) = setup()?;
    let loaded = load(&image, &runtime, &mut ctx)?;
    assert_eq!(loaded.roots, [Word::fixnum(43)]);
    Ok(())
}

#[test]

fn a_load_reports_each_failed_allocation() -> Result<(), ImageError> {
    let image = image()?;
    for failures in 0..256 {
        let (runtime, mut ctx) = setup()?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(failures)
            .map_err(ObjectError::Storage)?;
        let loaded = load(&image, &runtime, &mut ctx);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ObjectError::Storage)?;
        match loaded {
            Ok(loaded) => {
                assert_eq!(loaded.roots.len(), 8);
                assert!(failures > 8, "only {failures} allocations were needed");
                return Ok(());
            }
            Err(error) => assert!(
                matches!(error, ImageError::Object(ObjectError::Storage(_))),
                "after {failures}: {error:?}"
            ),
        }
    }
    Err(ImageError::Object(ObjectError::Layout))
}
