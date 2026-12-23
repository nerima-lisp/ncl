//! `COERCE` on vectors of every representation.

use ncl_arrays::{ArrayElementType, ArrayOptions, make_array};
use ncl_object::{FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr};

fn call_coerce(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: Word,
    type_name: &str,
) -> Result<Word, ObjectError> {
    ncl_object::with_rooted_slice(ctx, &[object], |ctx, object| {
        let package = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        let name = Package::from_word(package)
            .intern(ctx, runtime, type_name)?
            .0;
        let function = runtime
            .function(ctx, "COMMON-LISP", "COERCE")
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)?;
        let object = *object.first().ok_or(ObjectError::TypeError)?;
        runtime.call_builtin(ctx, function, &[object, name])
    })
}

#[test]
fn a_filled_vector_converts_up_to_its_fill_pointer() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    ncl_types::register(&runtime)?;
    ncl_types::builtins::register(&runtime)?;
    let vector = make_array(
        &mut ctx,
        &runtime,
        &[3],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(1),
            adjustable: false,
            fill_pointer: Some(2),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    let list = call_coerce(&runtime, &mut ctx, vector, "LIST")?;
    assert_eq!(car(&ctx, list)?, Word::fixnum(1));
    assert_eq!(car(&ctx, cdr(&ctx, list)?)?, Word::fixnum(1));
    assert_eq!(cdr(&ctx, cdr(&ctx, list)?)?, Word::NIL);
    assert_eq!(
        call_coerce(&runtime, &mut ctx, Word::fixnum(0), "COMPLEX")?,
        Word::fixnum(0)
    );
    assert_eq!(
        call_coerce(&runtime, &mut ctx, Word::TRUE, "CHARACTER")?,
        Word::character(u32::from('T'))
    );
    Ok(())
}
