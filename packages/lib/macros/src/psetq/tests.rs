use super::{expand, expand_multiple_value_setq};
use crate::{elements, list, symbol};
use ncl_object::{
    BuiltinArgs, HeapRootedWord, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

#[test]
fn psetq_preserves_variables_and_values_under_gc_stress() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "PSETQ")?;
    let variable_a = symbol(&mut ctx, &runtime, "VARIABLE-A")?;
    let variable_a = HeapRootedWord::new(&ctx, variable_a)?;
    let value_a = symbol(&mut ctx, &runtime, "VALUE-A")?;
    let value_a = HeapRootedWord::new(&ctx, value_a)?;
    let variable_b = symbol(&mut ctx, &runtime, "VARIABLE-B")?;
    let variable_b = HeapRootedWord::new(&ctx, variable_b)?;
    let value_b = symbol(&mut ctx, &runtime, "VALUE-B")?;
    let value_b = HeapRootedWord::new(&ctx, value_b)?;
    let input_form = list(
        &mut ctx,
        &runtime,
        &[
            operator,
            variable_a.get(),
            value_a.get(),
            variable_b.get(),
            value_b.get(),
        ],
    )?;
    let input_form = HeapRootedWord::new(&ctx, input_form)?;
    let mut values = MultipleValues::new();
    let psetf = symbol(&mut ctx, &runtime, "PSETF")?;
    let psetf = HeapRootedWord::new(&ctx, psetf)?;
    let args = [input_form.get()];
    let input = BuiltinArgs::new(&args);

    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let expansion = expand(&mut ctx, &runtime, &input, &mut values)?;
    assert_eq!(
        elements(&mut ctx, expansion)?,
        [
            psetf.get(),
            variable_a.get(),
            value_a.get(),
            variable_b.get(),
            value_b.get(),
        ]
    );
    Ok(())
}

fn expansion_error(
    name: &str,
    arguments: impl FnOnce(&mut ThreadContext, &Runtime) -> Result<Vec<Word>, ObjectError>,
) -> Result<Option<ObjectError>, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut words = vec![symbol(&mut ctx, &runtime, name)?];
    words.extend(arguments(&mut ctx, &runtime)?);
    let input = [list(&mut ctx, &runtime, &words)?];
    let input = BuiltinArgs::new(&input);
    let callback = if name == "PSETQ" {
        expand
    } else {
        expand_multiple_value_setq
    };
    Ok(callback(&mut ctx, &runtime, &input, &mut MultipleValues::new()).err())
}

#[test]
fn psetq_rejects_a_missing_value_and_a_place_that_is_not_a_symbol() -> Result<(), ObjectError> {
    let missing = expansion_error("PSETQ", |ctx, runtime| Ok(vec![symbol(ctx, runtime, "X")?]))?;
    assert_eq!(missing, Some(ObjectError::TypeError));
    let compound = expansion_error("PSETQ", |ctx, runtime| {
        let car = symbol(ctx, runtime, "CAR")?;
        Ok(vec![list(ctx, runtime, &[car])?, Word::fixnum(1)])
    })?;
    assert_eq!(compound, Some(ObjectError::TypeError));
    Ok(())
}

#[test]
fn multiple_value_setq_rejects_a_missing_form_and_a_place_that_is_not_a_symbol()
-> Result<(), ObjectError> {
    let missing = expansion_error("MULTIPLE-VALUE-SETQ", |_, _| Ok(vec![Word::NIL]))?;
    assert_eq!(missing, Some(ObjectError::TypeError));
    let compound = expansion_error("MULTIPLE-VALUE-SETQ", |ctx, runtime| {
        let variables = list(ctx, runtime, &[Word::fixnum(1)])?;
        Ok(vec![variables, Word::NIL])
    })?;
    assert_eq!(compound, Some(ObjectError::TypeError));
    Ok(())
}

/// The words of `(nth index list)`, given its operator.
fn assert_nth(
    ctx: &mut ThreadContext,
    form: Word,
    operator: &HeapRootedWord,
    index: i64,
) -> Result<(), ObjectError> {
    let parts = elements(ctx, form)?;
    assert_eq!(parts.first(), Some(&operator.get()));
    assert_eq!(parts.get(1), Some(&Word::fixnum(index)));
    Ok(())
}

#[test]
fn multiple_value_setq_without_variables_returns_the_primary_value() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let operator = symbol(&mut ctx, &runtime, "MULTIPLE-VALUE-SETQ")?;
    let value_form = symbol(&mut ctx, &runtime, "VALUE-FORM")?;
    let input_form = list(&mut ctx, &runtime, &[operator, Word::NIL, value_form])?;
    let input_form = HeapRootedWord::new(&ctx, input_form)?;
    let let_operator = symbol(&mut ctx, &runtime, "LET*")?;
    let let_operator = HeapRootedWord::new(&ctx, let_operator)?;
    let nth = symbol(&mut ctx, &runtime, "NTH")?;
    let nth = HeapRootedWord::new(&ctx, nth)?;
    let args = [input_form.get()];
    let input = BuiltinArgs::new(&args);
    let mut values = MultipleValues::new();

    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let expansion = expand_multiple_value_setq(&mut ctx, &runtime, &input, &mut values)?;
    let outer = elements(&mut ctx, expansion)?;
    assert_eq!(outer.len(), 3);
    assert_eq!(outer.first().copied(), Some(let_operator.get()));
    assert_nth(&mut ctx, outer[2], &nth, 0)
}

#[test]
fn multiple_value_setq_roots_variables_across_allocations() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let operator = symbol(&mut ctx, &runtime, "MULTIPLE-VALUE-SETQ")?;
    let variable_a = symbol(&mut ctx, &runtime, "VARIABLE-A")?;
    let variable_a = HeapRootedWord::new(&ctx, variable_a)?;
    let variable_b = symbol(&mut ctx, &runtime, "VARIABLE-B")?;
    let variable_b = HeapRootedWord::new(&ctx, variable_b)?;
    let variable_list = list(&mut ctx, &runtime, &[variable_a.get(), variable_b.get()])?;
    let variable_list = HeapRootedWord::new(&ctx, variable_list)?;
    let value_form = symbol(&mut ctx, &runtime, "VALUE-FORM")?;
    let value_form = HeapRootedWord::new(&ctx, value_form)?;
    let input_form = list(
        &mut ctx,
        &runtime,
        &[operator, variable_list.get(), value_form.get()],
    )?;
    let input_form = HeapRootedWord::new(&ctx, input_form)?;
    let nth = symbol(&mut ctx, &runtime, "NTH")?;
    let nth = HeapRootedWord::new(&ctx, nth)?;
    let setq = symbol(&mut ctx, &runtime, "SETQ")?;
    let setq = HeapRootedWord::new(&ctx, setq)?;
    let args = [input_form.get()];
    let input = BuiltinArgs::new(&args);
    let mut values = MultipleValues::new();

    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let expansion = expand_multiple_value_setq(&mut ctx, &runtime, &input, &mut values)?;
    let outer = elements(&mut ctx, expansion)?;
    let [_, bindings, first, second, primary] = outer[..] else {
        return Err(ObjectError::TypeError);
    };
    let bindings = elements(&mut ctx, bindings)?;
    assert_eq!(bindings.len(), 1);
    let binding = elements(&mut ctx, bindings[0])?;
    let list_call = elements(&mut ctx, binding[1])?;
    assert_eq!(list_call.get(1), Some(&value_form.get()));

    for (index, store, variable) in [(0, first, &variable_a), (1, second, &variable_b)] {
        let store = elements(&mut ctx, store)?;
        let store_bindings = elements(&mut ctx, store[1])?;
        let store_binding = elements(&mut ctx, store_bindings[0])?;
        assert_nth(&mut ctx, store_binding[1], &nth, index)?;
        let assignment = elements(&mut ctx, store[2])?;
        assert_eq!(assignment, [setq.get(), variable.get(), store_binding[0]]);
    }
    assert_nth(&mut ctx, primary, &nth, 0)
}

#[test]
fn an_empty_argument_frame_is_a_type_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let input = BuiltinArgs::new(&[]);
    for callback in [expand, expand_multiple_value_setq] {
        assert_eq!(
            callback(&mut ctx, &runtime, &input, &mut MultipleValues::new()),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}
