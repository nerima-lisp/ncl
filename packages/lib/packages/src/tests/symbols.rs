#![expect(
    clippy::unwrap_used,
    reason = "symbol tests create valid package fixtures before asserting cells and property lists"
)]

use super::super::*;
use ncl_object::{
    FunctionObject, ObjectError, make_string, make_symbol, symbol_name, symbol_value,
};

#[test]
fn symbol_cells_and_plist_round_trip() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register(&runtime).unwrap();
    let symbol = Package::from_word(runtime.ensure_package(&mut ctx, "N25-SYMBOL").unwrap())
        .intern(&mut ctx, &runtime, "X")
        .unwrap()
        .0;
    let set = FunctionObject::try_from(runtime.function(&mut ctx, "COMMON-LISP", "SET").unwrap())
        .unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, set, &[symbol, Word::fixnum(7)]),
        Ok(Word::fixnum(7))
    );
    assert_eq!(symbol_value(&ctx, symbol), Ok(Word::fixnum(7)));
    let get = FunctionObject::try_from(runtime.function(&mut ctx, "COMMON-LISP", "GET").unwrap())
        .unwrap();
    let key = make_symbol(&mut ctx, &runtime, Word::NIL).unwrap();
    let value_pair = ncl_object::make_cons(&mut ctx, &runtime, Word::TRUE, Word::NIL).unwrap();
    let plist = ncl_object::make_cons(&mut ctx, &runtime, key, value_pair).unwrap();
    ctx.write_object_slot(symbol, ncl_object::symbol_offset::PLIST, plist)
        .unwrap();
    assert_eq!(
        runtime.call_builtin(&mut ctx, get, &[symbol, key]),
        Ok(Word::TRUE)
    );
}

#[test]
fn make_symbol_builtin_creates_uninterned_symbol_and_checks_designator() -> Result<(), ObjectError>
{
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let function = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "MAKE-SYMBOL")
            .ok_or(ObjectError::Layout)?,
    )?;
    let name = make_string(&mut ctx, &runtime, &['N', '2', '5'])?;
    let symbol = runtime.call_builtin(&mut ctx, function, &[name])?;
    let symbol_name = symbol_name(&ctx, symbol)?;
    assert_eq!(ncl_object::string_length(&ctx, symbol_name)?, 3);
    assert_eq!(ncl_object::string_ref(&ctx, symbol_name, 0)?, 'N');
    assert_eq!(ncl_object::string_ref(&ctx, symbol_name, 1)?, '2');
    assert_eq!(ncl_object::string_ref(&ctx, symbol_name, 2)?, '5');
    assert_eq!(ncl_object::symbol_package(&ctx, symbol)?, Word::NIL);
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(25)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn copy_symbol_preserves_cells_only_when_requested() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let name = make_string(&mut ctx, &runtime, &['C', 'O', 'P', 'Y'])?;
    let source = make_symbol(&mut ctx, &runtime, name)?;
    let value_pair = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(19), Word::NIL)?;
    let plist = ncl_object::make_cons(&mut ctx, &runtime, Word::TRUE, value_pair)?;
    let function_word = runtime
        .function(&mut ctx, "COMMON-LISP", "COPY-SYMBOL")
        .ok_or(ObjectError::Layout)?;
    for (slot, value) in [
        (ncl_object::symbol_offset::VALUE, Word::fixnum(17)),
        (ncl_object::symbol_offset::FUNCTION, function_word),
        (ncl_object::symbol_offset::PLIST, plist),
    ] {
        ctx.write_object_slot(source, slot, value)?;
    }
    let function = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "COPY-SYMBOL")
            .ok_or(ObjectError::Layout)?,
    )?;
    let copied = runtime.call_builtin(&mut ctx, function, &[source, Word::TRUE])?;
    assert_ne!(copied, source);
    assert_eq!(symbol_name(&ctx, copied)?, name);
    assert_eq!(symbol_value(&ctx, copied)?, Word::fixnum(17));
    assert_eq!(ncl_object::symbol_function(&ctx, copied)?, function_word);
    assert_eq!(ncl_object::symbol_plist(&ctx, copied)?, plist);
    let empty = runtime.call_builtin(&mut ctx, function, &[source])?;
    assert_eq!(symbol_value(&ctx, empty)?, Word::UNBOUND);
    assert_eq!(ncl_object::symbol_function(&ctx, empty)?, Word::UNBOUND);
    assert_eq!(ncl_object::symbol_plist(&ctx, empty)?, Word::NIL);
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn text_accepts_character_designators_and_rejects_integers() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert_eq!(
        super::text(&ctx, Word::character(u32::from('λ')))?.as_str(),
        "λ"
    );
    assert_eq!(
        super::text(&ctx, Word::fixnum(7)),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn text_resolves_symbol_and_string_designators() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = make_string(&mut ctx, &runtime, &['λ', 'x'])?;
    let symbol = make_symbol(&mut ctx, &runtime, name)?;
    assert_eq!(super::text(&ctx, name)?, "λx");
    assert_eq!(super::text(&ctx, symbol)?, "λx");
    Ok(())
}
