//! Symbol cell accessors refuse words that are not mutable symbols.

use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, global_symbol_macro, make_cons, make_symbol,
    set_symbol_plist, set_symbol_special, set_symbol_value, symbol_function, symbol_plist,
};

fn registered() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

#[test]
fn a_fixnum_has_no_symbol_cells() -> Result<(), ObjectError> {
    let (_runtime, mut ctx) = registered()?;
    let one = Word::fixnum(1);
    assert!(set_symbol_value(&mut ctx, one, Word::NIL).is_err());
    assert!(symbol_function(&ctx, one).is_err());
    assert!(symbol_plist(&ctx, one).is_err());
    Ok(())
}

#[test]
fn nil_cannot_be_modified() -> Result<(), ObjectError> {
    let (_runtime, mut ctx) = registered()?;
    assert_eq!(
        set_symbol_plist(&mut ctx, Word::NIL, Word::NIL),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        set_symbol_special(&mut ctx, Word::NIL, true),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        set_symbol_value(&mut ctx, Word::NIL, Word::NIL),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn a_property_list_means_no_expansion_until_the_property_exists() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = registered()?;
    let symbol = make_symbol(&mut ctx, &runtime, Word::NIL)?;
    let plist = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    set_symbol_plist(&mut ctx, symbol, plist)?;
    assert_eq!(global_symbol_macro(&mut ctx, &runtime, symbol)?, None);
    runtime.ensure_package(&mut ctx, "NCL")?;
    assert_eq!(global_symbol_macro(&mut ctx, &runtime, symbol)?, None);
    Ok(())
}
