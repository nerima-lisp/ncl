//! Tests of the setters behind the `setf` places of the array accessors.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_arrays::register_layouts(&runtime)?;
    ncl_lib_arrays::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, package, name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, args)
}

fn call_setf_function(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    accessor: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    let (accessor, _) = Package::from_word(package).intern(ctx, runtime, accessor)?;
    let function = runtime
        .setf_function(ctx, accessor)?
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, args)
}

fn array(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    dimensions: &[usize],
    element_type: ArrayElementType,
    fill_pointer: Option<usize>,
) -> Result<Word, ObjectError> {
    make_array(
        ctx,
        runtime,
        dimensions,
        ArrayOptions {
            element_type,
            initial_element: Word::fixnum(0),
            adjustable: false,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
}

const NCL: &str = "NCL-EXT";
const CL: &str = "COMMON-LISP";
const ZERO: Word = Word::fixnum(0);
const ONE: Word = Word::fixnum(1);
const TWO: Word = Word::fixnum(2);

#[test]
fn bit_set_stores_a_bit_at_the_subscripts() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bits = array(&runtime, &mut ctx, &[2, 3], ArrayElementType::Bit, None)?;
    assert_eq!(
        call(&runtime, &mut ctx, NCL, "BIT-SET", &[bits, ONE, TWO, ONE])?,
        ONE
    );
    assert_eq!(call(&runtime, &mut ctx, CL, "BIT", &[bits, ONE, TWO])?, ONE);
    assert_eq!(
        call(&runtime, &mut ctx, CL, "BIT", &[bits, ONE, ONE])?,
        ZERO
    );
    for arguments in [
        vec![bits, ONE, TWO, TWO],
        vec![bits, ONE, ONE],
        vec![bits, TWO, ZERO, ONE],
        vec![bits],
        vec![ONE, ZERO, ONE],
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, NCL, "BIT-SET", &arguments),
            Err(ObjectError::TypeError)
        );
    }
    let general = array(&runtime, &mut ctx, &[2], ArrayElementType::T, None)?;
    assert_eq!(
        call(&runtime, &mut ctx, NCL, "BIT-SET", &[general, ZERO, ONE]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn row_major_aref_set_stores_at_the_row_major_index() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let general = array(&runtime, &mut ctx, &[2, 2], ArrayElementType::T, None)?;
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            NCL,
            "ROW-MAJOR-AREF-SET",
            &[general, TWO, ONE]
        )?,
        ONE
    );
    assert_eq!(
        call(&runtime, &mut ctx, CL, "AREF", &[general, ONE, ZERO])?,
        ONE
    );
    for index in [Word::fixnum(4), Word::fixnum(-1), Word::NIL] {
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                NCL,
                "ROW-MAJOR-AREF-SET",
                &[general, index, ONE]
            ),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn fill_pointer_set_accepts_zero_through_the_capacity() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = array(&runtime, &mut ctx, &[2], ArrayElementType::T, Some(1))?;
    for value in [ZERO, TWO] {
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                NCL,
                "FILL-POINTER-SET",
                &[vector, value]
            )?,
            value
        );
        assert_eq!(
            call(&runtime, &mut ctx, CL, "FILL-POINTER", &[vector])?,
            value
        );
    }
    for value in [Word::fixnum(3), Word::fixnum(-1), Word::NIL] {
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                NCL,
                "FILL-POINTER-SET",
                &[vector, value]
            ),
            Err(ObjectError::TypeError)
        );
    }
    let plain = array(&runtime, &mut ctx, &[2], ArrayElementType::T, None)?;
    assert_eq!(
        call(&runtime, &mut ctx, NCL, "FILL-POINTER-SET", &[plain, ONE]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn setf_functions_take_the_value_first() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let general = array(&runtime, &mut ctx, &[2, 2], ArrayElementType::T, None)?;
    assert_eq!(
        call_setf_function(&runtime, &mut ctx, "AREF", &[TWO, general, ONE, ZERO])?,
        TWO
    );
    assert_eq!(
        call(&runtime, &mut ctx, CL, "AREF", &[general, ONE, ZERO])?,
        TWO
    );
    let bits = array(&runtime, &mut ctx, &[2], ArrayElementType::Bit, None)?;
    for (accessor, index) in [("BIT", ZERO), ("SBIT", ONE)] {
        assert_eq!(
            call_setf_function(&runtime, &mut ctx, accessor, &[ONE, bits, index])?,
            ONE
        );
        assert_eq!(call(&runtime, &mut ctx, CL, accessor, &[bits, index])?, ONE);
        assert_eq!(
            call_setf_function(&runtime, &mut ctx, accessor, &[TWO, bits, index]),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}
