//! Save and load of vectors whose element type is the empty type.

use ncl_arrays::{ArrayElementType, make_filled_vector};
use ncl_image::{ImageError, load, save};
use ncl_object::{Runtime, ThreadContext, array_dimensions, specialized_array_element_type};

#[test]
fn vectors_of_nil_keep_their_length_and_element_type() -> Result<(), ImageError> {
    for length in [0, 1, 3] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let vector = make_filled_vector(
            &mut ctx,
            &runtime,
            ArrayElementType::Nil,
            length,
            ArrayElementType::Nil.default_initial_element(),
        )?;
        let image = save(&runtime, &mut ctx, &[vector], &[])?;

        let restored = Runtime::new()?;
        let mut other = ThreadContext::new();
        other.register(&restored)?;
        other.set_gc_stress(true);
        let roots = load(&image, &restored, &mut other)?.roots;
        assert_eq!(roots.len(), 1);
        for vector in roots {
            assert_eq!(array_dimensions(&other, vector), Ok(vec![length]));
            assert_eq!(
                specialized_array_element_type(&other, vector),
                Ok(ArrayElementType::Nil)
            );
        }
    }
    Ok(())
}
