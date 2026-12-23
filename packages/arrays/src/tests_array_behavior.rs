use super::*;
use ncl_object::make_simple_vector;

fn filled_with(value: i64) -> AdjustOptions<'static> {
    AdjustOptions {
        initial_element: Some(Word::fixnum(value)),
        ..AdjustOptions::default()
    }
}

fn filled_with_nil() -> AdjustOptions<'static> {
    AdjustOptions {
        initial_element: Some(Word::NIL),
        ..AdjustOptions::default()
    }
}

#[test]
fn multidimensional_displaced_and_adjusted_arrays_preserve_values() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let array = make_array(
        &mut ctx,
        &runtime,
        &[2, 2],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(0),
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    assert_eq!(array_dimensions(&ctx, array)?, vec![2, 2]);
    assert_eq!(array_element_type(&ctx, array)?, ArrayElementType::T);
    assert_eq!(array_displacement(&ctx, array)?, (Word::NIL, 0));
    assert!(adjustable_array_p(&ctx, array)?);
    assert!(!array_has_fill_pointer_p(&ctx, array)?);
    assert_eq!(fill_pointer(&ctx, array), Err(ObjectError::TypeError));
    array_row_major_set(&mut ctx, array, 3, Word::fixnum(9))?;
    assert_eq!(array_row_major_ref(&ctx, array, 3)?, Word::fixnum(9));
    assert_eq!(
        array_row_major_ref(&ctx, array, 4),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        array_row_major_set(&mut ctx, array, 4, Word::fixnum(1)),
        Err(ObjectError::TypeError)
    );

    // CLHS ADJUST-ARRAY: an actually adjustable array keeps its identity, and
    // each element keeps its subscripts.
    let adjusted = adjust_array(&mut ctx, &runtime, array, &[3, 3], filled_with(7))?;
    assert_eq!(adjusted, array);
    assert_eq!(array_dimensions(&ctx, array)?, vec![3, 3]);
    assert_eq!(array_row_major_ref(&ctx, array, 4)?, Word::fixnum(9));
    assert_eq!(array_row_major_ref(&ctx, array, 2)?, Word::fixnum(7));
    assert_eq!(array_row_major_ref(&ctx, array, 8)?, Word::fixnum(7));
    adjust_array(&mut ctx, &runtime, array, &[2, 1], filled_with(6))?;
    assert_eq!(array_dimensions(&ctx, array)?, vec![2, 1]);
    assert_eq!(array_row_major_ref(&ctx, array, 1)?, Word::fixnum(0));
    assert_eq!(
        array_row_major_ref(&ctx, array, 2),
        Err(ObjectError::TypeError)
    );

    let target = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    )?;
    let displaced = make_array(
        &mut ctx,
        &runtime,
        &[2],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: None,
            displaced_to: Some(target),
            displaced_index_offset: 1,
        },
    )?;
    assert_eq!(array_displacement(&ctx, displaced)?, (target, 1));
    assert_eq!(array_row_major_ref(&ctx, displaced, 0)?, Word::fixnum(2));
    array_row_major_set(&mut ctx, displaced, 1, Word::fixnum(8))?;
    assert_eq!(simple_vector_ref(&ctx, target, 2)?, Word::fixnum(8));
    assert_eq!(
        set_fill_pointer(&mut ctx, displaced, 1),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

fn assert_adjust_array_preserves_fill_pointer(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> Result<(), ObjectError> {
    // CLHS ADJUST-ARRAY with a nil fill-pointer argument leaves the old pointer unchanged.
    let vector = make_array(
        ctx,
        runtime,
        &[2],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(5),
            adjustable: true,
            fill_pointer: Some(1),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    let adjusted = adjust_array(ctx, runtime, vector, &[3], filled_with(9))?;
    assert_eq!(array_dimensions(ctx, adjusted)?, vec![3]);
    assert_eq!(fill_pointer(ctx, adjusted), Ok(1));
    assert_eq!(array_row_major_ref(ctx, adjusted, 0)?, Word::fixnum(5));
    assert_eq!(array_row_major_ref(ctx, adjusted, 1)?, Word::fixnum(5));
    assert_eq!(array_row_major_ref(ctx, adjusted, 2)?, Word::fixnum(9));
    Ok(())
}

#[test]
fn vector_push_pop_and_invalid_array_operations_return_values() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let vector = make_array(
        &mut ctx,
        &runtime,
        &[2],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: true,
            fill_pointer: Some(0),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    assert!(adjustable_array_p(&ctx, vector)?);
    assert!(array_has_fill_pointer_p(&ctx, vector)?);
    assert_eq!(fill_pointer(&ctx, vector), Ok(0));
    assert_eq!(
        adjust_array(
            &mut ctx,
            &runtime,
            vector,
            &[1, 1],
            AdjustOptions::default()
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        set_fill_pointer(&mut ctx, vector, 5),
        Err(ObjectError::TypeError)
    );
    assert_eq!(vector_push(&mut ctx, vector, Word::fixnum(4))?, Some(0));
    assert_eq!(vector_pop(&mut ctx, vector)?, Word::fixnum(4));
    assert_eq!(vector_pop(&mut ctx, vector), Err(ObjectError::TypeError));
    assert_eq!(
        vector_push_extend(&mut ctx, &runtime, vector, Word::fixnum(5), 0),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        array_row_major_ref(&ctx, Word::NIL, 0),
        Err(ObjectError::TypeError)
    );

    let fixed = make_array(
        &mut ctx,
        &runtime,
        &[1],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: Some(1),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    assert_eq!(
        vector_push_extend(&mut ctx, &runtime, fixed, Word::fixnum(8), 1),
        Err(ObjectError::TypeError)
    );
    // CLHS ADJUST-ARRAY returns a new array for one that is not adjustable.
    let grown = adjust_array(&mut ctx, &runtime, fixed, &[2], filled_with(3))?;
    assert_ne!(grown, fixed);
    assert_eq!(array_dimensions(&ctx, fixed)?, vec![1]);
    assert_eq!(array_dimensions(&ctx, grown)?, vec![2]);
    assert_eq!(array_row_major_ref(&ctx, grown, 1)?, Word::fixnum(3));

    assert_rank_zero_rejects_vector_push(&runtime, &mut ctx)?;
    assert_adjust_array_preserves_fill_pointer(&runtime, &mut ctx)?;
    Ok(())
}

fn assert_rank_zero_rejects_vector_push(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> Result<(), ObjectError> {
    let rank_zero = make_array(
        ctx,
        runtime,
        &[],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    write(
        ctx,
        rank_zero,
        metadata_offset(0, 0),
        Word::fixnum(0),
        layout::widetag::NON_SIMPLE_ARRAY,
    )?;
    write(
        ctx,
        rank_zero,
        metadata_offset(0, 3),
        Word::fixnum(
            i64::try_from(layout::array_offset::FLAG_HAS_FILL_POINTER)
                .map_err(|_| ObjectError::Layout)?,
        ),
        layout::widetag::NON_SIMPLE_ARRAY,
    )?;
    assert_eq!(array_dimensions(ctx, rank_zero)?, Vec::<usize>::new());
    assert_eq!(vector_push(ctx, rank_zero, Word::fixnum(1)), Ok(None));
    assert_eq!(
        vector_push_extend(ctx, runtime, rank_zero, Word::fixnum(1), 1),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn adjust_array_displaces_only_without_cycles() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::fixnum(1),
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let base = make_array(&mut ctx, &runtime, &[3], options)?;
    let view = make_array(
        &mut ctx,
        &runtime,
        &[2],
        ArrayOptions {
            displaced_to: Some(base),
            ..options
        },
    )?;
    let displaced = |target, offset| AdjustOptions {
        displaced_to: Some(target),
        displaced_index_offset: offset,
        ..AdjustOptions::default()
    };
    // A cycle, and a window past the end of the target.
    for (target, offset) in [(view, 0), (base, 0)] {
        assert_eq!(
            adjust_array(&mut ctx, &runtime, base, &[2], displaced(target, offset)),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(
        adjust_array(&mut ctx, &runtime, view, &[3], displaced(base, 1)),
        Err(ObjectError::TypeError)
    );
    // Leaving displacement copies what the view showed.
    array_row_major_set(&mut ctx, base, 1, Word::fixnum(5))?;
    adjust_array(&mut ctx, &runtime, view, &[2], AdjustOptions::default())?;
    assert_eq!(array_displacement(&ctx, view)?, (Word::NIL, 0));
    array_row_major_set(&mut ctx, base, 1, Word::fixnum(6))?;
    assert_eq!(array_row_major_ref(&ctx, view, 1)?, Word::fixnum(5));
    Ok(())
}

#[test]
fn growth_without_an_initial_element_uses_the_element_type_default() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    for (element_type, element) in [
        (ArrayElementType::Character, Word::character(u32::from('a'))),
        (ArrayElementType::Signed, Word::fixnum(3)),
        (ArrayElementType::T, Word::fixnum(4)),
    ] {
        let vector = make_array(
            &mut ctx,
            &runtime,
            &[1],
            ArrayOptions {
                element_type,
                initial_element: element,
                adjustable: true,
                fill_pointer: Some(0),
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?;
        vector_push_extend(&mut ctx, &runtime, vector, element, 1)?;
        vector_push_extend(&mut ctx, &runtime, vector, element, 1)?;
        // The third push outgrows two elements and leaves spare ones behind.
        let (index, grown) = vector_push_extend(&mut ctx, &runtime, vector, element, 4)?;
        assert_eq!(index, 2);
        assert_eq!(grown, vector);
        assert_eq!(array_row_major_ref(&ctx, grown, 2)?, element);
        assert_eq!(
            array_row_major_ref(&ctx, grown, 3)?,
            element_type.default_initial_element()
        );
        if element_type != ArrayElementType::T {
            assert_eq!(
                adjust_array(&mut ctx, &runtime, grown, &[8], filled_with_nil()),
                Err(ObjectError::TypeError)
            );
        }
    }
    Ok(())
}
