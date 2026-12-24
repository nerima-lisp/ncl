//! Allocation of a general vector far larger than one page.

use ncl_arrays::{
    ArrayElementType, ArrayOptions, array_row_major_ref, make_array, register_layouts,
};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

#[test]
fn a_vector_of_two_to_the_twentieth_elements_fits_in_the_heap() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    register_layouts(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let length = 1 << 20;
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::fixnum(7),
        adjustable: false,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let array = make_array(&mut ctx, &runtime, &[length], options)?;
    assert_eq!(
        array_row_major_ref(&ctx, array, length - 1)?,
        Word::fixnum(7)
    );
    Ok(())
}
