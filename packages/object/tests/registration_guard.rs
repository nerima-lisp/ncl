//! Registration guard behavior during initialization.

#[cfg(debug_assertions)]
#[test]
fn nested_registration_panics_and_unwinding_restores_the_guard()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{Runtime, ThreadContext};

    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.without_nested_registration(|_| {
            let mut nested = ThreadContext::new();
            nested.register(&runtime)
        })
    }));
    let Some(payload) = result.err() else {
        return Err("nested registration did not panic".into());
    };
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied());
    assert_eq!(
        message,
        Some("nested context registration during initialization")
    );
    drop(context);
    let mut next = ThreadContext::new();
    next.register(&runtime)?;
    Ok(())
}
