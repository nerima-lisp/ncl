//! `ADJUST-ARRAY` options, displacement and the queries on non-simple arrays.

use ncl_arrays::{
    AdjustOptions, ArrayElementType, ArrayOptions, adjust_array, array_dimensions,
    array_displacement, array_row_major_ref, array_row_major_set, fill_pointer, is_string,
    make_array, vector_length, vector_push_extend,
};
use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, array_offset, make_simple_vector,
    make_specialized_array, put,
};

const PLAIN: ArrayOptions = ArrayOptions {
    element_type: ArrayElementType::T,
    initial_element: Word::NIL,
    adjustable: false,
    fill_pointer: None,
    displaced_to: None,
    displaced_index_offset: 0,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

fn displaced(target: Word, offset: usize) -> AdjustOptions<'static> {
    AdjustOptions {
        displaced_to: Some(target),
        displaced_index_offset: offset,
        ..AdjustOptions::default()
    }
}

#[test]
fn adjust_array_displaces_only_without_cycles() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let options = ArrayOptions {
        initial_element: Word::fixnum(1),
        adjustable: true,
        ..PLAIN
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
    // A cycle through another array, and one through the array itself.
    for target in [view, base] {
        assert_eq!(
            adjust_array(&mut ctx, &runtime, base, &[2], displaced(target, 0)),
            Err(ObjectError::TypeError)
        );
    }
    // A window past the end of the target.
    assert_eq!(
        adjust_array(&mut ctx, &runtime, view, &[3], displaced(base, 1)),
        Err(ObjectError::TypeError)
    );
    // Leaving displacement copies what the view showed.
    array_row_major_set(&mut ctx, base, 1, Word::fixnum(5))?;
    adjust_array(&mut ctx, &runtime, view, &[2], AdjustOptions::default())?;
    assert_eq!(array_displacement(&ctx, view), Ok((Word::NIL, 0)));
    array_row_major_set(&mut ctx, base, 1, Word::fixnum(6))?;
    assert_eq!(array_row_major_ref(&ctx, view, 1), Ok(Word::fixnum(5)));
    Ok(())
}

#[test]
fn adjust_array_rejects_dimensions_that_do_not_fit() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], PLAIN)?;
    let filled = make_array(
        &mut ctx,
        &runtime,
        &[4],
        ArrayOptions {
            fill_pointer: Some(4),
            ..PLAIN
        },
    )?;
    let cases: [(Word, &[usize], ObjectError); 3] = [
        (matrix, &[usize::MAX, 2], ObjectError::Layout),
        (Word::TRUE, &[1], ObjectError::TypeError),
        // The kept fill pointer is past the new end.
        (filled, &[2], ObjectError::TypeError),
    ];
    for (object, dimensions, expected) in cases {
        assert_eq!(
            adjust_array(
                &mut ctx,
                &runtime,
                object,
                dimensions,
                AdjustOptions::default()
            ),
            Err(expected),
            "{dimensions:?}"
        );
    }
    Ok(())
}

#[test]
fn adjust_array_rejects_options_that_do_not_fit() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = make_array(
        &mut ctx,
        &runtime,
        &[2],
        ArrayOptions {
            adjustable: true,
            ..PLAIN
        },
    )?;
    let target = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; 4])?;
    let fixnums = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Fixnum,
        &[Word::fixnum(7), Word::fixnum(8)],
    )?;
    let contents = [Word::fixnum(1), Word::fixnum(2)];
    for (options, expected) in [
        (
            AdjustOptions {
                contents: contents.get(..1),
                ..AdjustOptions::default()
            },
            ObjectError::TypeError,
        ),
        (
            AdjustOptions {
                initial_element: Some(Word::NIL),
                ..displaced(target, 0)
            },
            ObjectError::TypeError,
        ),
        (
            AdjustOptions {
                contents: Some(&contents),
                ..displaced(target, 0)
            },
            ObjectError::TypeError,
        ),
        (displaced(target, usize::MAX), ObjectError::Layout),
        (displaced(fixnums, 0), ObjectError::TypeError),
        (displaced(Word::TRUE, 0), ObjectError::TypeError),
    ] {
        assert_eq!(
            adjust_array(&mut ctx, &runtime, vector, &[2], options),
            Err(expected),
            "{options:?}"
        );
    }
    assert_eq!(array_dimensions(&ctx, vector), Ok(vec![2]));
    assert_eq!(array_displacement(&ctx, vector), Ok((Word::NIL, 0)));
    Ok(())
}

#[test]
fn adjusting_a_fixnum_vector_keeps_its_elements() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let old = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Fixnum,
        &[Word::fixnum(7)],
    )?;
    let new = adjust_array(&mut ctx, &runtime, old, &[2], AdjustOptions::default())?;
    assert_eq!(array_row_major_ref(&ctx, new, 0), Ok(Word::fixnum(7)));
    assert_eq!(array_row_major_ref(&ctx, new, 1), Ok(Word::fixnum(0)));
    Ok(())
}

#[test]
fn adjusting_an_array_that_overruns_its_target_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let target = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let overrunning = make_array(
        &mut ctx,
        &runtime,
        &[1],
        ArrayOptions {
            displaced_to: Some(target),
            displaced_index_offset: 0,
            ..PLAIN
        },
    )?;
    put(
        &mut ctx,
        overrunning,
        array_offset::DYNAMIC_BASE + 3,
        Word::fixnum(1),
    )?;
    let read = array_row_major_ref(&ctx, overrunning, 0);
    assert!(read.is_err());
    assert_eq!(
        adjust_array(
            &mut ctx,
            &runtime,
            overrunning,
            &[1],
            AdjustOptions::default()
        ),
        read
    );
    Ok(())
}

#[test]
fn an_offset_needs_a_displacement_target() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let options = ArrayOptions {
        displaced_index_offset: 1,
        ..PLAIN
    };
    assert_eq!(
        make_array(&mut ctx, &runtime, &[1], options),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn only_vectors_are_strings_and_have_a_length() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let characters = ArrayOptions {
        element_type: ArrayElementType::Character,
        initial_element: Word::character(97),
        ..PLAIN
    };
    let matrix = make_array(&mut ctx, &runtime, &[1, 1], characters)?;
    assert!(!is_string(&ctx, matrix));
    assert_eq!(vector_length(&ctx, matrix), Err(ObjectError::TypeError));
    assert!(!is_string(&ctx, Word::TRUE));
    assert_eq!(vector_length(&ctx, Word::TRUE), Err(ObjectError::TypeError));
    let vector = make_array(&mut ctx, &runtime, &[2], characters)?;
    assert!(is_string(&ctx, vector));
    assert_eq!(vector_length(&ctx, vector), Ok(2));
    Ok(())
}

#[test]
fn vector_push_extend_rejects_an_element_of_another_type() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let string = make_array(
        &mut ctx,
        &runtime,
        &[1],
        ArrayOptions {
            element_type: ArrayElementType::Character,
            initial_element: Word::character(97),
            adjustable: true,
            fill_pointer: Some(1),
            ..PLAIN
        },
    )?;
    assert_eq!(
        vector_push_extend(&mut ctx, &runtime, string, Word::fixnum(1), 1),
        Err(ObjectError::TypeError)
    );
    assert_eq!(fill_pointer(&ctx, string), Ok(1));
    assert_eq!(array_dimensions(&ctx, string), Ok(vec![1]));
    Ok(())
}

#[test]
fn growth_without_an_initial_element_uses_the_element_type_default() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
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
                adjust_array(
                    &mut ctx,
                    &runtime,
                    grown,
                    &[8],
                    AdjustOptions {
                        initial_element: Some(Word::NIL),
                        ..AdjustOptions::default()
                    }
                ),
                Err(ObjectError::TypeError)
            );
        }
    }
    Ok(())
}
