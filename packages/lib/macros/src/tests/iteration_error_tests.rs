use super::*;

#[test]
fn iteration_macros_propagate_declaration_symbol_errors() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut registration_ctx = ThreadContext::new();
    registration_ctx.register(&runtime)?;
    crate::register(&runtime, &mut registration_ctx)?;
    drop(registration_ctx);
    let mut ctx = ThreadContext::new();

    assert!(leading_declaration_count(&mut ctx, &runtime, std::iter::empty()).is_err());
    assert!(dolist(&mut ctx, &runtime, &[]).is_err());
    assert!(dotimes(&mut ctx, &runtime, &[]).is_err());
    Ok(())
}

#[test]
fn iteration_macros_propagate_body_car_errors() -> Result<()> {
    let foreign_runtime = Runtime::new()?;
    let mut foreign_ctx = ThreadContext::new();
    foreign_ctx.register(&foreign_runtime)?;
    let foreign_form = list(&mut foreign_ctx, &foreign_runtime, &[Word::fixnum(7)])?;

    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let variable = symbol(&mut ctx, &runtime, "ITEM")?;
    let dolist_spec = list(&mut ctx, &runtime, &[variable, Word::NIL])?;
    let dotimes_spec = list(&mut ctx, &runtime, &[variable, Word::fixnum(1)])?;

    // The body cons passes the tag check but cannot be read from this runtime's heap.
    assert!(matches!(
        dolist(&mut ctx, &runtime, &[dolist_spec, foreign_form]),
        Err(ObjectError::Storage(_))
    ));
    assert!(matches!(
        dotimes(&mut ctx, &runtime, &[dotimes_spec, foreign_form]),
        Err(ObjectError::Storage(_))
    ));
    Ok(())
}

#[test]
fn hash_table_iterator_rejects_malformed_specifications() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let name = symbol(&mut ctx, &runtime, "NEXT")?;
    let short = list(&mut ctx, &runtime, &[name])?;
    let long = list(&mut ctx, &runtime, &[name, Word::NIL, Word::NIL])?;
    let non_symbol = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::NIL])?;

    for input in [
        vec![],
        vec![Word::fixnum(1)],
        vec![short],
        vec![long],
        vec![non_symbol],
    ] {
        assert_eq!(
            expand_with_hash_table_iterator(&mut ctx, &runtime, &input),
            Err(ObjectError::TypeError),
            "{input:?}"
        );
    }
    Ok(())
}
