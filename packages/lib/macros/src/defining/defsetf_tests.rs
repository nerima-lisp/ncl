use super::*;
use crate::form::elements;

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

/// Expand `(defsetf access definition...)` and return the stored value form.
fn stored_value(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    definition: &[Word],
) -> Result<Word, ObjectError> {
    let definition = HeapRootedWords::new(ctx, definition)?;
    let access = symbol(ctx, runtime, "ACCESS")?;
    let access = HeapRootedWord::new(ctx, access)?;
    let mut form = vec![symbol(ctx, runtime, "DEFSETF")?, access.get()];
    form.extend(words(definition.as_slice()));
    let form = list(ctx, runtime, &form)?;
    let mut values = ncl_object::MultipleValues::new();
    let expansion = defsetf(runtime, ctx, &[form], &mut values)?;
    let store = required(&elements(ctx, expansion)?, 1)?;
    required(&elements(ctx, store)?, 2)
}

/// Return the operands of `form` after checking its operator.
fn operands(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    form: Word,
    operator: &str,
) -> Result<Vec<Word>, ObjectError> {
    let parts = elements(ctx, form)?;
    let (actual, operands) = parts.split_first().ok_or(ObjectError::TypeError)?;
    assert_eq!(*actual, symbol(ctx, runtime, operator)?, "{operator}");
    Ok(operands.to_vec())
}

#[test]
fn long_form_keeps_declarations_documentation_and_the_named_block() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    ctx.set_strict_forwarding(true);
    let mut names = HeapRootedWords::default();
    for name in [
        "FIRST-STORE",
        "SECOND-STORE",
        "OBJECT",
        "&OPTIONAL",
        "INDEX",
    ] {
        let word = symbol(&mut ctx, &runtime, name)?;
        names.push(&ctx, word)?;
    }
    let [first, second, object, optional, index] = names.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let place = [object.get(), optional.get(), index.get()];
    let place = list(&mut ctx, &runtime, &place)?;
    let place = HeapRootedWord::new(&ctx, place)?;
    let stores = list(&mut ctx, &runtime, &[first.get(), second.get()])?;
    let stores = HeapRootedWord::new(&ctx, stores)?;
    let ignore = symbol(&mut ctx, &runtime, "IGNORE")?;
    let ignored = list(&mut ctx, &runtime, &[ignore, index.get()])?;
    let ignored = HeapRootedWord::new(&ctx, ignored)?;
    let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
    let declaration = list(&mut ctx, &runtime, &[declare, ignored.get()])?;
    let declaration = HeapRootedWord::new(&ctx, declaration)?;
    let documentation = ncl_object::make_string(&mut ctx, &runtime, &['d', 'o', 'c'])?;
    let documentation = HeapRootedWord::new(&ctx, documentation)?;
    let definition = [
        place.get(),
        stores.get(),
        declaration.get(),
        documentation.get(),
        Word::fixnum(1),
        Word::fixnum(2),
    ];
    ctx.set_gc_stress(true);
    let value = stored_value(&runtime, &mut ctx, &definition)?;
    ctx.set_gc_stress(false);

    let value = operands(&runtime, &mut ctx, value, "LIST")?;
    let [function, stored_documentation, store_count] = value.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    assert_eq!(*stored_documentation, documentation.get());
    assert_eq!(*store_count, Word::fixnum(2));
    let function = operands(&runtime, &mut ctx, *function, "FUNCTION")?;
    let lambda = operands(&runtime, &mut ctx, required(&function, 0)?, "LAMBDA")?;
    let [parameters, body] = lambda.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    assert_eq!(elements(&mut ctx, *parameters)?.len(), 1);
    let body = operands(&runtime, &mut ctx, *body, "LET*")?;
    let [bindings, kept_declaration, block] = body.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let mut bound = Vec::new();
    for binding in elements(&mut ctx, *bindings)? {
        bound.push(ncl_object::car(&ctx, binding)?);
    }
    let variables = [first.get(), second.get(), object.get(), index.get()];
    bound.retain(|name| variables.contains(name));
    assert_eq!(bound, variables);
    assert_eq!(*kept_declaration, declaration.get());
    let block = operands(&runtime, &mut ctx, *block, "BLOCK")?;
    let access = symbol(&mut ctx, &runtime, "ACCESS")?;
    assert_eq!(block, [access, Word::fixnum(1), Word::fixnum(2)]);
    Ok(())
}

#[test]
fn a_string_after_the_first_form_is_not_documentation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let store = symbol(&mut ctx, &runtime, "STORE")?;
    let stores = list(&mut ctx, &runtime, &[store])?;
    let text = ncl_object::make_string(&mut ctx, &runtime, &['x'])?;
    let value = stored_value(
        &runtime,
        &mut ctx,
        &[Word::NIL, stores, Word::fixnum(1), text],
    )?;
    let value = elements(&mut ctx, value)?;
    assert_eq!(required(&value, 2)?, Word::NIL);
    Ok(())
}

#[test]
fn malformed_and_unsupported_long_forms_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let store = symbol(&mut ctx, &runtime, "STORE")?;
    let stores = list(&mut ctx, &runtime, &[store])?;
    let number_store = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let dotted = ncl_object::make_cons(&mut ctx, &runtime, store, Word::fixnum(1))?;
    let mut definitions = vec![
        vec![],
        vec![Word::NIL],
        vec![Word::fixnum(1), stores, Word::NIL],
        vec![Word::NIL, store, Word::NIL],
        vec![Word::NIL, number_store, Word::NIL],
        vec![Word::NIL, dotted, Word::NIL],
        vec![dotted, stores, Word::NIL],
    ];
    for name in UNSUPPORTED_KEYWORDS {
        let keyword = symbol(&mut ctx, &runtime, name)?;
        let parameters = list(&mut ctx, &runtime, &[keyword, store])?;
        definitions.push(vec![parameters, stores, Word::NIL]);
        definitions.push(vec![Word::NIL, parameters, Word::NIL]);
    }
    for name in PLACE_ONLY_KEYWORDS {
        let keyword = symbol(&mut ctx, &runtime, name)?;
        let parameters = list(&mut ctx, &runtime, &[keyword, store])?;
        definitions.push(vec![Word::NIL, parameters, Word::NIL]);
    }
    let optional = symbol(&mut ctx, &runtime, "&OPTIONAL")?;
    let rest = symbol(&mut ctx, &runtime, "&REST")?;
    let nested_optional = list(&mut ctx, &runtime, &[stores, Word::NIL])?;
    let bad_supplied = list(&mut ctx, &runtime, &[store, Word::NIL, stores])?;
    let too_long = list(&mut ctx, &runtime, &[store, Word::NIL, store, store])?;
    for parameters in [
        &[Word::NIL][..],
        &[stores],
        &[rest, stores],
        &[optional, nested_optional],
        &[optional, bad_supplied],
        &[optional, too_long],
        &[optional, store, rest, stores],
    ] {
        let parameters = list(&mut ctx, &runtime, parameters)?;
        definitions.push(vec![parameters, stores, Word::NIL]);
    }
    for name in UNSUPPORTED_DECLARATIONS {
        let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
        let identifier = symbol(&mut ctx, &runtime, name)?;
        let specifier = list(&mut ctx, &runtime, &[identifier, store])?;
        let declaration = list(&mut ctx, &runtime, &[declare, specifier])?;
        definitions.push(vec![Word::NIL, stores, declaration, Word::NIL]);
    }
    for (index, definition) in definitions.iter().enumerate() {
        assert!(
            matches!(
                stored_value(&runtime, &mut ctx, definition),
                Err(ObjectError::TypeError)
            ),
            "definition {index}"
        );
    }
    Ok(())
}
