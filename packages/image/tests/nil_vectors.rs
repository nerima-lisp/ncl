//! Save and load of the vector whose element type is the empty type.

use ncl_image::{ImageError, load, save};
use ncl_object::{
    ArrayElementType, Runtime, ThreadContext, array_dimensions, make_specialized_array,
    specialized_array_element_type,
};

#[test]
fn an_empty_vector_of_nil_keeps_its_element_type() -> Result<(), ImageError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let vector = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Nil, &[])?;
    let image = save(&runtime, &mut ctx, &[vector], &[])?;

    let restored = Runtime::new()?;
    let mut other = ThreadContext::new();
    other.register(&restored)?;
    other.set_gc_stress(true);
    let roots = load(&image, &restored, &mut other)?.roots;
    assert_eq!(roots.len(), 1);
    for vector in roots {
        assert_eq!(array_dimensions(&other, vector), Ok(vec![0]));
        assert_eq!(
            specialized_array_element_type(&other, vector),
            Ok(ArrayElementType::Nil)
        );
    }
    Ok(())
}
