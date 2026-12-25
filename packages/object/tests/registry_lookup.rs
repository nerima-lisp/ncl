//! Registry lookups keep working when the heap has no room left.

use ncl_object::{ObjectError, Runtime, ThreadContext, allocate};
use ncl_sys::{HeapConfig, StorageCondition, Word};

#[test]
fn registry_lookups_succeed_on_an_exhausted_heap() -> Result<(), ObjectError> {
    let config = HeapConfig {
        dynamic_space_size: 16 * 1024 * 1024,
        bytes_considered_between_gcs: 4 * 1024 * 1024,
    };
    let root_count = config.dynamic_space_size / (64 * std::mem::size_of::<Word>()) + 128;
    let runtime = Runtime::with_config(config)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    runtime.define_class(&mut ctx, "LOOKUP-CLASS", Word::TRUE)?;
    runtime.define_function(&mut ctx, "NCL-TEST", "LOOKUP", Word::TRUE)?;

    ncl_object::with_rooted_slice(&mut ctx, &vec![Word::NIL; root_count], |ctx, roots| {
        let mut allocated = 0;
        for words in [64, 16, 4, 1] {
            loop {
                match allocate(ctx, &runtime, 0x7f, words) {
                    Ok(value) => {
                        roots[allocated] = value;
                        allocated += 1;
                    }
                    Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => break,
                    Err(error) => return Err(error),
                }
            }
        }

        assert_eq!(runtime.class(ctx, "LOOKUP-CLASS"), Some(Word::TRUE));
        assert_eq!(runtime.class(ctx, "UNKNOWN"), None);
        assert_eq!(
            runtime.function(ctx, "NCL-TEST", "LOOKUP"),
            Some(Word::TRUE)
        );
        assert_eq!(runtime.function(ctx, "NCL-TEST", "UNKNOWN"), None);
        Ok(())
    })
}

#[test]
fn a_structure_name_must_be_a_symbol() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    assert!(runtime.structure_class_name(&ctx, Word::fixnum(1)).is_err());
    Ok(())
}
