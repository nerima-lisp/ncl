use super::*;

#[test]
fn register_propagates_unregistered_context_errors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert!(register(&mut ctx, &runtime).is_err());
    Ok(())
}
