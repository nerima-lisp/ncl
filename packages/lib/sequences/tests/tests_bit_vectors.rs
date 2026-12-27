//! Tests for bit-vector sequence operations.

use ncl_object::{ArrayElementType, FunctionObject, ObjectError, Runtime, ThreadContext, Word};

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let args = roots.iter().map(|root| root.get()).collect::<Vec<_>>();
        runtime.call_builtin(ctx, function, &args)
    })
}

fn assert_bits(ctx: &ThreadContext, value: Word, bits: &[i64]) -> Result<(), ObjectError> {
    assert_eq!(
        ncl_arrays::array_element_type(ctx, value)?,
        ArrayElementType::Bit
    );
    assert_eq!(ncl_object::array_dimensions(ctx, value)?, [bits.len()]);
    for (index, bit) in bits.iter().enumerate() {
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, value, index)?,
            Word::fixnum(*bit)
        );
    }
    Ok(())
}

fn symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, package)
        .ok_or(ObjectError::Layout)?;
    Ok(ncl_object::Package::from_word(package)
        .intern(ctx, runtime, name)?
        .0)
}

#[test]
fn remove_preserves_bit_vector_type() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let bits = ncl_object::make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[1, 0, 1].map(Word::fixnum),
    )?;
    let result = call(&mut ctx, &runtime, "REMOVE", &[Word::fixnum(0), bits])?;
    assert_bits(&ctx, result, &[1, 1])
}

#[test]
fn concatenate_bit_vectors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let kind = symbol(&mut ctx, &runtime, "COMMON-LISP", "BIT-VECTOR")?;
    let bits = ncl_object::make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[1, 0].map(Word::fixnum),
    )?;
    let result = call(&mut ctx, &runtime, "CONCATENATE", &[kind, bits])?;
    assert_bits(&ctx, result, &[1, 0])
}

#[test]
fn replace_honors_start1() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let start1 = symbol(&mut ctx, &runtime, "KEYWORD", "START1")?;
    let destination =
        ncl_object::make_simple_vector(&mut ctx, &runtime, &[1, 0, 1].map(Word::fixnum))?;
    ncl_object::with_roots(&mut ctx, &[destination, start1], |ctx, roots| {
        let source = ncl_object::make_simple_vector(ctx, &runtime, &[0, 0].map(Word::fixnum))?;
        let result = call(
            ctx,
            &runtime,
            "REPLACE",
            &[roots[0].get(), source, roots[1].get(), Word::fixnum(1)],
        )?;
        for (index, value) in [1, 0, 0].into_iter().enumerate() {
            assert_eq!(
                ncl_object::simple_vector_ref(ctx, result, index)?,
                Word::fixnum(value)
            );
        }
        Ok(())
    })
}

#[test]
fn active_and_empty_bit_vectors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let bits = ncl_arrays::make_array(
        &mut ctx,
        &runtime,
        &[4],
        ncl_arrays::ArrayOptions {
            element_type: ArrayElementType::Bit,
            initial_element: Word::fixnum(1),
            adjustable: true,
            fill_pointer: Some(2),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    ncl_object::with_roots(&mut ctx, &[bits], |ctx, roots| {
        let source = &roots[0];
        let part = call(ctx, &runtime, "SUBSEQ", &[source.get(), Word::fixnum(0)])?;
        assert_bits(ctx, part, &[1, 1])?;
        let reversed = call(ctx, &runtime, "REVERSE", &[source.get()])?;
        assert_bits(ctx, reversed, &[1, 1])?;
        let distinct = call(ctx, &runtime, "REMOVE-DUPLICATES", &[source.get()])?;
        assert_bits(ctx, distinct, &[1])?;
        let empty = call(ctx, &runtime, "SUBSEQ", &[source.get(), Word::fixnum(2)])?;
        assert_bits(ctx, empty, &[])?;
        let reversed = call(ctx, &runtime, "REVERSE", &[empty])?;
        assert_bits(ctx, reversed, &[])?;
        call(ctx, &runtime, "FILL", &[source.get(), Word::fixnum(0)])?;
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 0)?,
            Word::fixnum(0)
        );
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 2)?,
            Word::fixnum(1)
        );
        let replacement = ncl_object::make_specialized_array(
            ctx,
            &runtime,
            ArrayElementType::Bit,
            &[1, 1, 1].map(Word::fixnum),
        )?;
        call(ctx, &runtime, "REPLACE", &[source.get(), replacement])?;
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 0)?,
            Word::fixnum(1)
        );
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 1)?,
            Word::fixnum(1)
        );
        let start = symbol(ctx, &runtime, "KEYWORD", "START1")?;
        let zeros = ncl_object::make_specialized_array(
            ctx,
            &runtime,
            ArrayElementType::Bit,
            &[0, 0].map(Word::fixnum),
        )?;
        call(
            ctx,
            &runtime,
            "REPLACE",
            &[source.get(), zeros, start, Word::fixnum(1)],
        )?;
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 0)?,
            Word::fixnum(1)
        );
        assert_eq!(
            ncl_arrays::array_row_major_ref(ctx, source.get(), 1)?,
            Word::fixnum(0)
        );
        Ok(())
    })
}

#[test]
fn replace_honors_both_ranges_and_overlap() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let keys = ["START1", "END1", "START2", "END2"]
        .into_iter()
        .map(|name| symbol(&mut ctx, &runtime, "KEYWORD", name))
        .collect::<Result<Vec<_>, _>>()?;
    ncl_object::with_roots(&mut ctx, &keys, |ctx, keys| {
        let vector =
            ncl_object::make_simple_vector(ctx, &runtime, &[0, 1, 2, 3, 4].map(Word::fixnum))?;
        ncl_object::with_roots(ctx, &[vector], |ctx, roots| {
            let result = call(
                ctx,
                &runtime,
                "REPLACE",
                &[
                    roots[0].get(),
                    roots[0].get(),
                    keys[0].get(),
                    Word::fixnum(1),
                    keys[1].get(),
                    Word::fixnum(4),
                    keys[2].get(),
                    Word::fixnum(0),
                    keys[3].get(),
                    Word::fixnum(2),
                ],
            )?;
            for (index, value) in [0, 0, 1, 3, 4].into_iter().enumerate() {
                assert_eq!(
                    ncl_object::simple_vector_ref(ctx, result, index)?,
                    Word::fixnum(value)
                );
            }
            let result = call(
                ctx,
                &runtime,
                "REPLACE",
                &[
                    roots[0].get(),
                    roots[0].get(),
                    keys[0].get(),
                    Word::fixnum(1),
                    keys[0].get(),
                    Word::fixnum(0),
                    keys[1].get(),
                    Word::NIL,
                    keys[2].get(),
                    Word::fixnum(0),
                    keys[3].get(),
                    Word::fixnum(2),
                ],
            )?;
            for (index, value) in [0, 0, 0, 3, 4].into_iter().enumerate() {
                assert_eq!(
                    ncl_object::simple_vector_ref(ctx, result, index)?,
                    Word::fixnum(value)
                );
            }
            assert_eq!(
                call(
                    ctx,
                    &runtime,
                    "REPLACE",
                    &[
                        roots[0].get(),
                        roots[0].get(),
                        keys[2].get(),
                        Word::fixnum(4),
                        keys[3].get(),
                        Word::fixnum(3)
                    ]
                ),
                Err(ObjectError::TypeError)
            );
            Ok(())
        })
    })
}

#[test]
fn replace_rejects_invalid_bounds_and_accepts_empty_range() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let vector =
        ncl_object::make_simple_vector(&mut ctx, &runtime, &[0, 1, 2, 3, 4].map(Word::fixnum))?;
    ncl_object::with_roots(&mut ctx, &[vector], |ctx, roots| {
        for (name, number) in [("START1", -1), ("END1", 6), ("START2", 6), ("END2", 6)] {
            let key = symbol(ctx, &runtime, "KEYWORD", name)?;
            assert_eq!(
                call(
                    ctx,
                    &runtime,
                    "REPLACE",
                    &[roots[0].get(), roots[0].get(), key, Word::fixnum(number)]
                ),
                Err(ObjectError::TypeError)
            );
        }
        let start = symbol(ctx, &runtime, "KEYWORD", "START1")?;
        let result = call(
            ctx,
            &runtime,
            "REPLACE",
            &[roots[0].get(), roots[0].get(), start, Word::fixnum(5)],
        )?;
        assert_eq!(
            ncl_object::simple_vector_ref(ctx, result, 4)?,
            Word::fixnum(4)
        );
        Ok(())
    })
}

#[test]
fn registered_sequence_operations_preserve_bit_vectors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    let bits = ncl_object::make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[1, 0, 1].map(Word::fixnum),
    )?;
    ncl_object::with_roots(&mut ctx, &[bits], |ctx, roots| {
        let source = roots.first().ok_or(ObjectError::Layout)?;
        assert_eq!(
            call(ctx, &runtime, "LENGTH", &[source.get()])?,
            Word::fixnum(3)
        );
        assert_eq!(
            call(ctx, &runtime, "ELT", &[source.get(), Word::fixnum(1)])?,
            Word::fixnum(0)
        );
        let part = call(
            ctx,
            &runtime,
            "SUBSEQ",
            &[source.get(), Word::fixnum(0), Word::fixnum(1)],
        )?;
        assert_bits(ctx, part, &[1])?;
        let reverse = call(ctx, &runtime, "REVERSE", &[source.get()])?;
        assert_bits(ctx, reverse, &[1, 0, 1])?;
        let copy = call(ctx, &runtime, "COPY-SEQ", &[source.get()])?;
        assert_bits(ctx, copy, &[1, 0, 1])?;
        let distinct = call(ctx, &runtime, "REMOVE-DUPLICATES", &[source.get()])?;
        assert_bits(ctx, distinct, &[0, 1])?;
        assert_eq!(
            call(ctx, &runtime, "POSITION", &[Word::fixnum(0), source.get()])?,
            Word::fixnum(1)
        );
        assert_eq!(
            call(ctx, &runtime, "COUNT", &[Word::fixnum(1), source.get()])?,
            Word::fixnum(2)
        );
        let other = ncl_object::make_specialized_array(
            ctx,
            &runtime,
            ArrayElementType::Bit,
            &[1, 1, 0].map(Word::fixnum),
        )?;
        ncl_object::with_roots(ctx, &[other], |ctx, others| {
            let other = others.first().ok_or(ObjectError::Layout)?;
            let reversed = call(ctx, &runtime, "NREVERSE", &[other.get()])?;
            assert_bits(ctx, reversed, &[0, 1, 1])?;
            assert_eq!(
                call(ctx, &runtime, "REPLACE", &[other.get(), source.get()])?,
                other.get()
            );
            assert_bits(ctx, other.get(), &[1, 0, 1])?;
            Ok(())
        })?;
        assert_eq!(
            call(ctx, &runtime, "FILL", &[source.get(), Word::fixnum(0)])?,
            source.get()
        );
        assert_bits(ctx, source.get(), &[0, 0, 0])?;
        assert!(call(ctx, &runtime, "FILL", &[source.get(), Word::fixnum(2)]).is_err());
        assert_bits(ctx, source.get(), &[0, 0, 0])?;
        Ok(())
    })
}
