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

#[test]
fn registered_sequence_operations_preserve_bit_vectors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime)?;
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
