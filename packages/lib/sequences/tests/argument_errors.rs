//! Tests for the element comparison and in-place updates of the sequence builtins.

use ncl_arrays::ArrayOptions;
use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime)?;
    Ok((runtime, ctx))
}

fn builtin(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(builtin(ctx, runtime, name)?)?;
    runtime.call_builtin_from_generated_code(ctx, function, args)
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, items: &[Word]) -> Result<Word, ObjectError> {
    call(ctx, runtime, "LIST", items)
}

#[test]
fn elements_are_compared_with_eql_by_default() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let element = HeapRootedWord::new(&ctx, element.into())?;
    let items = list(&mut ctx, &runtime, &[Word::fixnum(1), element.get()])?;
    let items = HeapRootedWord::new(&ctx, items)?;
    let probe = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let probe = HeapRootedWord::new(&ctx, probe.into())?;
    let pattern = list(&mut ctx, &runtime, &[probe.get()])?;
    let pattern = HeapRootedWord::new(&ctx, pattern)?;
    assert_ne!(probe.get(), element.get());
    for (name, first, expected) in [
        ("COUNT", &probe, 1),
        ("POSITION", &probe, 1),
        ("SEARCH", &pattern, 1),
    ] {
        assert_eq!(
            call(&mut ctx, &runtime, name, &[first.get(), items.get()])?,
            Word::fixnum(expected),
            "{name}"
        );
    }
    let rest = call(&mut ctx, &runtime, "REMOVE", &[probe.get(), items.get()])?;
    assert_eq!(
        call(&mut ctx, &runtime, "LENGTH", &[rest])?,
        Word::fixnum(1)
    );
    Ok(())
}

#[test]
fn nreverse_updates_vectors_in_place() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let array = ncl_arrays::make_array(
        &mut ctx,
        &runtime,
        &[4],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(9),
            adjustable: true,
            fill_pointer: Some(3),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    let array = HeapRootedWord::new(&ctx, array)?;
    for index in 0..3_u8 {
        let value = Word::fixnum(i64::from(index));
        ncl_arrays::array_row_major_set(&mut ctx, array.get(), usize::from(index), value)?;
    }
    let reversed = call(&mut ctx, &runtime, "NREVERSE", &[array.get()])?;
    assert_eq!(reversed, array.get());
    assert_eq!(ncl_arrays::fill_pointer(&ctx, array.get()), Ok(3));
    assert_eq!(
        (0..4)
            .map(|index| ncl_arrays::array_row_major_ref(&ctx, array.get(), index))
            .collect::<Result<Vec<_>, _>>()?,
        [2, 1, 0, 9].map(Word::fixnum)
    );

    let text = ncl_object::make_string(&mut ctx, &runtime, &['a', 'b'])?;
    let text = HeapRootedWord::new(&ctx, text)?;
    let reversed = call(&mut ctx, &runtime, "NREVERSE", &[text.get()])?;
    assert_eq!(reversed, text.get());
    assert_eq!(ncl_object::string_ref(&ctx, text.get(), 0), Ok('b'));
    Ok(())
}
