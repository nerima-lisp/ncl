//! Loading damaged image files, restoring under forced collection, and saving
//! values the image cannot hold.

use ncl_hash_tables::{HashTable, HashTest, Weakness};
use ncl_image::{CodeImage, ImageError, load, save};
use ncl_object::{
    ArrayElementType, CodeObject, Complex, HeapRootedWord, Instance, ObjectError, Ratio, Runtime,
    ThreadContext, Word, car, instance_class, make_bignum_from_i128, make_closure,
    make_code_object, make_complex, make_cons, make_double, make_instance, make_ratio,
    make_simple_vector, make_specialized_array, make_string, make_structure, make_symbol,
    simple_vector_ref, slot_ref,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_hash_tables::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

/// One graph holding most record kinds, so that damage reaches their decoders.
fn mixed_image() -> Result<Vec<u8>, ImageError> {
    let (runtime, mut ctx) = setup()?;
    let mut roots = Vec::new();
    let name = make_string(&mut ctx, &runtime, &['a', 'b'])?;
    roots.push(HeapRootedWord::new(&ctx, name)?);
    let symbol = make_symbol(&mut ctx, &runtime, roots[0].get())?;
    roots.push(HeapRootedWord::new(&ctx, symbol)?);
    let cons = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    roots.push(HeapRootedWord::new(&ctx, cons)?);
    let bignum = make_bignum_from_i128(&mut ctx, &runtime, i128::from(u64::MAX))?.as_word();
    roots.push(HeapRootedWord::new(&ctx, bignum)?);
    let ratio = make_ratio(&mut ctx, &runtime, Word::fixnum(2), Word::fixnum(3))?.as_word();
    roots.push(HeapRootedWord::new(&ctx, ratio)?);
    let complex = make_complex(&mut ctx, &runtime, roots[4].get(), Word::fixnum(3))?.as_word();
    roots.push(HeapRootedWord::new(&ctx, complex)?);
    let double = make_double(&mut ctx, &runtime, 1.5)?.as_word();
    roots.push(HeapRootedWord::new(&ctx, double)?);
    let bits = [Word::fixnum(1), Word::fixnum(0)];
    let bits = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &bits)?;
    roots.push(HeapRootedWord::new(&ctx, bits)?);
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, roots[4].get(), roots[5].get())?;
    roots.push(table);
    let instance = make_instance(&mut ctx, &runtime, roots[2].get(), &[roots[0].get()])?;
    roots.push(HeapRootedWord::new(&ctx, instance.as_word())?);
    let package = runtime.ensure_package(&mut ctx, "IMAGE-MIXED")?;
    let (interned, _) = ncl_object::Package::from_word(package).intern(&mut ctx, &runtime, "X")?;
    let interned = HeapRootedWord::new(&ctx, interned)?;
    let layout = runtime.register_structure_layout(1)?;
    let structure = make_structure(&mut ctx, &runtime, layout, &[Word::NIL])?;
    let structure = HeapRootedWord::new(&ctx, structure)?;
    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL)?;
    let code = CodeObject::from_word(code.as_word());
    let closure = make_closure(
        &mut ctx,
        &runtime,
        0,
        Word::NIL,
        Word::NIL,
        code,
        &[Word::fixnum(5)],
    )?;
    // The leading roots are the ones the forced collection test reads back.
    let mut words = vec![interned.get(), structure.get(), closure.as_word()];
    words.extend(roots.iter().map(HeapRootedWord::get));
    let blob = CodeImage::from_raw(vec![0; 16], 0, 0, "blob".to_owned())?;
    save(&runtime, &mut ctx, &words, &[blob])
}

/// A load may succeed or fail, but the heap it leaves must survive a collection.
fn load_and_collect(image: &[u8]) -> Result<(), ImageError> {
    let (runtime, mut ctx) = setup()?;
    if load(image, &runtime, &mut ctx).is_ok() {
        ctx.collect(true)?;
    }
    Ok(())
}

#[test]
fn every_truncation_of_an_image_is_reported() -> Result<(), ImageError> {
    let image = mixed_image()?;
    let (runtime, mut ctx) = setup()?;
    load(&image, &runtime, &mut ctx)?;
    for end in 0..image.len() {
        let result = load(&image[..end], &runtime, &mut ctx);
        assert!(
            matches!(result, Err(ImageError::Truncated { .. })),
            "truncation at {end}: {result:?}"
        );
    }
    Ok(())
}

#[test]
fn every_rewritten_byte_of_an_image_returns() -> Result<(), ImageError> {
    let image = mixed_image()?;
    load_and_collect(&image)?;
    for offset in 0..image.len() {
        let byte = image[offset];
        for value in [0, 1, 7, 255, byte ^ 1, byte ^ 2, byte ^ 4, byte ^ 0x80] {
            let mut mutated = image.clone();
            mutated[offset] = value;
            eprintln!("image byte {offset} = {value}");
            load_and_collect(&mutated)?;
        }
    }
    Ok(())
}

#[test]
fn a_load_under_forced_collection_keeps_the_graph() -> Result<(), ImageError> {
    let (runtime, mut ctx) = setup()?;
    let class = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(7)])?;
    let class = HeapRootedWord::new(&ctx, class)?;
    let value = make_cons(&mut ctx, &runtime, Word::fixnum(8), Word::NIL)?;
    let value = HeapRootedWord::new(&ctx, value)?;
    let instance = make_instance(&mut ctx, &runtime, class.get(), &[value.get()])?;
    // Records are allocated in root order. The instance has to be young, and so
    // movable, when the allocation that fills its slots collects.
    let image = save(
        &runtime,
        &mut ctx,
        &[class.get(), instance.as_word(), value.get()],
        &[],
    )?;

    let (runtime, mut ctx) = setup()?;
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    // Stale copies on the Rust stack would otherwise pin what they point at.
    ctx.thread_access().set_conservative_scan_for_test(false);
    let roots = load(&image, &runtime, &mut ctx)?.roots;
    let [class, instance, value] = roots.as_slice() else {
        return Err(ImageError::Object(ObjectError::Layout));
    };
    let instance = Instance::from_word(*instance);
    assert_eq!(instance_class(&ctx, instance)?, *class);
    assert_eq!(slot_ref(&ctx, instance, 0)?, *value);
    assert_eq!(simple_vector_ref(&ctx, *class, 0)?, Word::fixnum(7));
    assert_eq!(car(&ctx, *value)?, Word::fixnum(8));
    Ok(())
}

#[test]
fn a_mixed_graph_loads_under_forced_collection() -> Result<(), ImageError> {
    let image = mixed_image()?;
    let (runtime, mut ctx) = setup()?;
    ctx.set_gc_stress(true);
    ctx.thread_access().set_conservative_scan_for_test(false);
    let roots = load(&image, &runtime, &mut ctx)?.roots;
    let [.., ratio, complex, _double, _bits, table, _instance] = roots.as_slice() else {
        return Err(ImageError::Object(ObjectError::Layout));
    };
    assert_eq!(
        ncl_object::ratio_numerator(&ctx, Ratio::from_word(*ratio))?,
        Word::fixnum(2)
    );
    assert_eq!(
        ncl_object::complex_real(&ctx, Complex::from_word(*complex))?,
        *ratio
    );
    assert_eq!(
        HashTable::from_word(*table).get(&mut ctx, *ratio)?,
        Some(*complex)
    );
    Ok(())
}

#[test]
fn an_array_of_heap_elements_is_not_saved() -> Result<(), ImageError> {
    let (runtime, mut ctx) = setup()?;
    let double = make_double(&mut ctx, &runtime, 1.5)?.as_word();
    let double = HeapRootedWord::new(&ctx, double)?;
    let array = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::DoubleFloat,
        &[double.get()],
    )?;
    assert_eq!(
        save(&runtime, &mut ctx, &[array], &[]),
        Err(ImageError::UnsupportedKind {
            kind: "specialized array with heap elements",
        })
    );
    Ok(())
}
