use super::call;
use ncl_arrays::{ArrayOptions, make_array};
use ncl_hash_tables::HashTable;
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, Instance, LispError, ObjectError, ObjectType,
    Package, Runtime, ThreadContext, Word, instance_offset, make_bignum_from_i128, make_complex,
    make_cons, make_double, make_instance, make_ratio, make_simple_vector, make_specialized_array,
    make_string, make_symbol, pop_root, push_root, slot_set,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_hash_tables::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn keyword(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::PackageConflict)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn assert_same_sxhash(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    mut make: impl FnMut(&Runtime, &mut ThreadContext) -> Result<Word, ObjectError>,
) -> Result<(), ObjectError> {
    let first = make(runtime, ctx)?;
    let first_hash = call(runtime, ctx, "SXHASH", &[first])?;
    let second = make(runtime, ctx)?;
    let second_hash = call(runtime, ctx, "SXHASH", &[second])?;
    assert_eq!(first_hash, second_hash);
    assert!(first_hash.as_fixnum().is_some_and(|value| value >= 0));
    Ok(())
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &['F', 'O', 'O'])
}

#[test]
fn sxhash_is_equal_for_separately_allocated_similar_objects() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    assert_same_sxhash(&runtime, &mut ctx, string)?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        let mut name = string(runtime, ctx)?;
        let token = push_root(ctx, &mut name);
        let symbol = make_symbol(ctx, runtime, name);
        assert!(pop_root(ctx, token));
        symbol
    })?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        make_cons(ctx, runtime, Word::fixnum(1), Word::NIL)
    })?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        Ok(make_double(ctx, runtime, 1.5)?.as_word())
    })?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        Ok(make_bignum_from_i128(ctx, runtime, 1 << 90)?.into())
    })?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        make_specialized_array(ctx, runtime, ArrayElementType::Bit, &[Word::fixnum(1); 3])
    })
}

#[test]
fn sxhash_reports_a_pathname_with_an_invalid_layout() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = make_string(&mut ctx, &runtime, &"PATHNAME".chars().collect::<Vec<_>>())?;
    let class = make_simple_vector(&mut ctx, &runtime, &[name])?;
    let class = HeapRootedWord::new(&ctx, class)?;
    let broken = make_instance(&mut ctx, &runtime, class.get(), &[Word::NIL])?;
    let broken = HeapRootedWord::new(&ctx, broken.into())?;
    let outer = make_instance(&mut ctx, &runtime, class.get(), &[Word::NIL])?;
    let outer = HeapRootedWord::new(&ctx, outer.into())?;
    slot_set(&mut ctx, Instance::from_word(outer.get()), 0, broken.get())?;
    call(&runtime, &mut ctx, "SXHASH", &[outer.get()])?;
    ctx.write_object_slot(broken.get(), instance_offset::SLOT_VECTOR, Word::fixnum(1))?;
    for path in [&broken, &outer] {
        assert_eq!(
            call(&runtime, &mut ctx, "SXHASH", &[path.get()]),
            Err(ObjectError::TypeError)
        );
    }
    ctx.write_object_slot(class.get(), 0, Word::NIL)?;
    assert_eq!(
        call(&runtime, &mut ctx, "SXHASH", &[outer.get()]),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn sxhash_of_a_string_matches_a_character_vector() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut simple = make_string(&mut ctx, &runtime, &['a', 'a'])?;
    let token = push_root(&mut ctx, &mut simple);
    let vector = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Character,
        &[Word::character(u32::from('a')); 2],
    )?;
    let vector_hash = call(&runtime, &mut ctx, "SXHASH", &[vector])?;
    assert_eq!(call(&runtime, &mut ctx, "SXHASH", &[simple])?, vector_hash);
    assert!(pop_root(&mut ctx, token));
    Ok(())
}

#[test]
fn sxhash_is_a_non_negative_fixnum() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for key in 0..64 {
        let hash = call(&runtime, &mut ctx, "SXHASH", &[Word::fixnum(key)])?;
        assert!(hash.as_fixnum().is_some_and(|value| value >= 0), "{key}");
    }
    Ok(())
}

fn vector(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    length: usize,
    element_type: ArrayElementType,
    initial_element: Word,
    fill_pointer: Option<usize>,
) -> Result<Word, ObjectError> {
    make_array(
        ctx,
        runtime,
        &[length],
        ArrayOptions {
            element_type,
            initial_element,
            adjustable: false,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
}

fn hash_of(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    mut word: Word,
) -> Result<Word, ObjectError> {
    let token = push_root(ctx, &mut word);
    let hash = call(runtime, ctx, "SXHASH", &[word]);
    assert!(pop_root(ctx, token));
    hash
}

#[test]
fn sxhash_covers_every_kind_equal_compares_by_value() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    ncl_arrays::register_layouts(&runtime)?;
    assert_same_sxhash(&runtime, &mut ctx, |_, _| Ok(Word::NIL))?;
    assert_same_sxhash(&runtime, &mut ctx, |_, _| Ok(Word::character(97)))?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        Ok(make_ratio(ctx, runtime, Word::fixnum(1), Word::fixnum(3))?.into())
    })?;
    assert_same_sxhash(&runtime, &mut ctx, |runtime, ctx| {
        Ok(make_complex(ctx, runtime, Word::fixnum(1), Word::fixnum(2))?.into())
    })?;

    let zero = make_double(&mut ctx, &runtime, 0.0)?.as_word();
    let zero = hash_of(&runtime, &mut ctx, zero)?;
    let negative_zero = make_double(&mut ctx, &runtime, -0.0)?.as_word();
    assert_eq!(hash_of(&runtime, &mut ctx, negative_zero)?, zero);

    let a = Word::character(97);
    let filled = vector(
        &runtime,
        &mut ctx,
        4,
        ArrayElementType::Character,
        a,
        Some(2),
    )?;
    let filled = hash_of(&runtime, &mut ctx, filled)?;
    let simple = make_string(&mut ctx, &runtime, &['a', 'a'])?;
    assert_eq!(hash_of(&runtime, &mut ctx, simple)?, filled);

    let one = Word::fixnum(1);
    let bits = vector(&runtime, &mut ctx, 5, ArrayElementType::Bit, one, Some(2))?;
    let bits = hash_of(&runtime, &mut ctx, bits)?;
    let simple_bits = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &[one; 2])?;
    assert_eq!(hash_of(&runtime, &mut ctx, simple_bits)?, bits);
    Ok(())
}

#[test]
fn sxhash_of_identity_compared_objects_ignores_their_contents() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    ncl_arrays::register_layouts(&runtime)?;
    let table = call(&runtime, &mut ctx, "MAKE-HASH-TABLE", &[])?;
    let identity = hash_of(&runtime, &mut ctx, table)?;
    let one = Word::fixnum(1);
    let general = vector(&runtime, &mut ctx, 2, ArrayElementType::T, one, None)?;
    assert_eq!(hash_of(&runtime, &mut ctx, general)?, identity);
    let grid = make_array(
        &mut ctx,
        &runtime,
        &[2, 2],
        ArrayOptions {
            element_type: ArrayElementType::Bit,
            initial_element: one,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    assert_eq!(hash_of(&runtime, &mut ctx, grid)?, identity);
    Ok(())
}

#[test]
fn sxhash_is_bounded_on_a_long_shared_structure() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut list = Word::NIL;
    let token = push_root(&mut ctx, &mut list);
    for _ in 0..80 {
        list = make_cons(&mut ctx, &runtime, list, list)?;
    }
    assert!(hash_of(&runtime, &mut ctx, list)?.as_fixnum().is_some());
    assert!(pop_root(&mut ctx, token));
    Ok(())
}

#[test]
fn sxhash_terminates_on_a_circular_list() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut cell = make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL)?;
    let token = push_root(&mut ctx, &mut cell);
    ncl_object::rplaca(&mut ctx, cell, cell)?;
    ncl_object::rplacd(&mut ctx, cell, cell)?;
    assert!(
        call(&runtime, &mut ctx, "SXHASH", &[cell])?
            .as_fixnum()
            .is_some()
    );
    assert!(pop_root(&mut ctx, token));
    Ok(())
}

/// Answers with the datum only for a `HASH-TABLE` type error.
const fn datum_of_a_hash_table_type_error(
    _: &mut ThreadContext,
    _: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    match error {
        LispError::TypeError {
            datum,
            expected: ObjectType::HashTable,
        } => Ok(datum),
        _ => Err(ObjectError::Unsupported),
    }
}

fn builtin(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<FunctionObject, ObjectError> {
    runtime
        .function(ctx, package, name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)
}

#[test]
fn a_non_table_argument_reports_its_datum_and_expected_type() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    runtime.register_lisp_error_converter(datum_of_a_hash_table_type_error);
    let datum = Word::fixnum(5);
    let key = Word::fixnum(1);
    let callback = runtime
        .function(&mut ctx, "COMMON-LISP", "HASH-TABLE-P")
        .ok_or(ObjectError::UndefinedFunction)?;
    for (package, name, arguments) in [
        ("COMMON-LISP", "GETHASH", &[key, datum][..]),
        ("NCL-EXT", "GETHASH-SET", &[key, datum, key]),
        ("COMMON-LISP", "REMHASH", &[key, datum]),
        ("COMMON-LISP", "CLRHASH", &[datum]),
        ("COMMON-LISP", "MAPHASH", &[callback, datum]),
        ("COMMON-LISP", "HASH-TABLE-COUNT", &[datum]),
        ("COMMON-LISP", "HASH-TABLE-SIZE", &[datum]),
        ("COMMON-LISP", "HASH-TABLE-TEST", &[datum]),
        ("COMMON-LISP", "HASH-TABLE-REHASH-SIZE", &[datum]),
        ("COMMON-LISP", "HASH-TABLE-REHASH-THRESHOLD", &[datum]),
    ] {
        let function = builtin(&runtime, &mut ctx, package, name)?;
        assert_eq!(
            runtime.call_builtin(&mut ctx, function, arguments),
            Err(ObjectError::TypeError),
            "{name}"
        );
        assert_eq!(ctx.take_pending_condition(), Some(datum), "{name}");
    }
    Ok(())
}

#[test]
fn make_hash_table_rejects_malformed_options() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let size = keyword(&runtime, &mut ctx, "SIZE")?;
    let threshold = keyword(&runtime, &mut ctx, "REHASH-THRESHOLD")?;
    let test = keyword(&runtime, &mut ctx, "TEST")?;
    let weakness = keyword(&runtime, &mut ctx, "WEAKNESS")?;
    let huge = make_bignum_from_i128(&mut ctx, &runtime, 1 << 90)?.into();
    for arguments in [
        [Word::fixnum(1), Word::fixnum(2)],
        [size, huge],
        [threshold, size],
        [test, Word::fixnum(5)],
        [weakness, Word::fixnum(5)],
    ] {
        assert!(call(&runtime, &mut ctx, "MAKE-HASH-TABLE", &arguments).is_err());
    }
    Ok(())
}

#[test]
fn gethash_set_stores_the_last_argument_when_a_default_is_present() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut table = call(&runtime, &mut ctx, "MAKE-HASH-TABLE", &[])?;
    let token = push_root(&mut ctx, &mut table);
    let set = runtime
        .function(&mut ctx, "NCL-EXT", "GETHASH-SET")
        .and_then(|word| ncl_object::FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    let key = Word::fixnum(1);
    let arguments = [key, table, Word::fixnum(10), Word::fixnum(20)];
    runtime.call_builtin(&mut ctx, set, &arguments)?;
    assert_eq!(
        HashTable::from_word(table).get(&mut ctx, key)?,
        Some(Word::fixnum(20))
    );
    assert!(pop_root(&mut ctx, token));
    Ok(())
}

#[test]
fn zero_size_and_zero_rehash_threshold_are_accepted() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let size = keyword(&runtime, &mut ctx, "SIZE")?;
    let threshold = keyword(&runtime, &mut ctx, "REHASH-THRESHOLD")?;
    let arguments = [size, Word::fixnum(0), threshold, Word::fixnum(0)];
    let mut table = call(&runtime, &mut ctx, "MAKE-HASH-TABLE", &arguments)?;
    let token = push_root(&mut ctx, &mut table);
    for index in 0..100 {
        HashTable::from_word(table).insert(
            &mut ctx,
            &runtime,
            Word::fixnum(index),
            Word::fixnum(index),
        )?;
    }
    assert_eq!(HashTable::from_word(table).count(&ctx)?, 100);
    assert!(HashTable::from_word(table).capacity(&ctx)? <= 4096);
    assert!(pop_root(&mut ctx, token));
    Ok(())
}
