//! Arrays whose element type is the empty type.

use ncl_arrays::{
    AdjustOptions, ArrayElementType, ArrayOptions, adjust_array, array_dimensions,
    array_element_type, array_row_major_set, is_string, make_array,
};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word, with_rooted_slice};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

const fn options(initial_element: Word) -> ArrayOptions {
    ArrayOptions {
        element_type: ArrayElementType::Nil,
        initial_element,
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    }
}

#[test]
fn arrays_of_nil_have_dimensions_but_accept_no_element() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let default = ArrayElementType::Nil.default_initial_element();
    for dimensions in [vec![], vec![0], vec![3], vec![2, 2]] {
        let array = make_array(&mut ctx, &runtime, &dimensions, options(default))?;
        assert_eq!(array_dimensions(&ctx, array), Ok(dimensions.clone()));
        assert_eq!(array_element_type(&ctx, array), Ok(ArrayElementType::Nil));
        assert_eq!(is_string(&ctx, array), dimensions.len() == 1);
        if dimensions.iter().product::<usize>() > 0 {
            for value in [default, Word::NIL, Word::fixnum(0)] {
                assert_eq!(
                    array_row_major_set(&mut ctx, array, 0, value),
                    Err(ObjectError::TypeError)
                );
            }
        }
    }
    assert_eq!(
        make_array(&mut ctx, &runtime, &[1], options(Word::NIL)),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn arrays_of_nil_are_adjusted_under_gc_stress() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let default = ArrayElementType::Nil.default_initial_element();
    let array = make_array(&mut ctx, &runtime, &[2, 3], options(default))?;
    with_rooted_slice(&mut ctx, &[array], |ctx, rooted| {
        for array in rooted {
            let adjusted = adjust_array(ctx, &runtime, *array, &[4, 1], AdjustOptions::default())?;
            assert_eq!(array_dimensions(ctx, adjusted), Ok(vec![4, 1]));
            assert_eq!(array_element_type(ctx, adjusted), Ok(ArrayElementType::Nil));
            assert_eq!(
                adjust_array(
                    ctx,
                    &runtime,
                    adjusted,
                    &[1, 1],
                    AdjustOptions {
                        initial_element: Some(default),
                        ..AdjustOptions::default()
                    },
                ),
                Err(ObjectError::TypeError)
            );
        }
        Ok(())
    })
}
