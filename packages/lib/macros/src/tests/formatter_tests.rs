use super::*;
use ncl_object::{HeapRootedWord, car, make_string};

#[test] // CLHS FORMATTER
fn formatter_expands_to_a_function_form_calling_the_runtime_half() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "FORMATTER")?;
    let operator = HeapRootedWord::new(&ctx, operator)?;
    let control = make_string(&mut ctx, &runtime, &['~', 'A'])?;
    let control = HeapRootedWord::new(&ctx, control)?;
    let installed = ncl_object::symbol_function(&ctx, operator.get())?;
    assert!(ncl_object::FunctionObject::try_from(installed).is_ok());
    let input = list(&mut ctx, &runtime, &[operator.get(), control.get()])?;
    let callback = callback_for("FORMATTER").ok_or(ObjectError::UndefinedFunction)?;
    let input_args = [input];
    let expansion = callback(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&input_args),
        &mut ncl_object::MultipleValues::new(),
    )?;
    let expansion = HeapRootedWord::new(&ctx, expansion)?;
    let function = symbol(&mut ctx, &runtime, "FUNCTION")?;
    assert_eq!(car(&ctx, expansion.get())?, function);
    Ok(())
}

#[test] // CLHS FORMATTER: the operand is one literal control string
fn formatter_rejects_malformed_forms() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let callback = callback_for("FORMATTER").ok_or(ObjectError::UndefinedFunction)?;
    let operator = symbol(&mut ctx, &runtime, "FORMATTER")?;
    let operator = HeapRootedWord::new(&ctx, operator)?;
    for operands in [&[][..], &[Word::fixnum(1)][..]] {
        let mut words = vec![operator.get()];
        words.extend_from_slice(operands);
        let input = list(&mut ctx, &runtime, &words)?;
        assert_eq!(
            callback(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[input]),
                &mut ncl_object::MultipleValues::new(),
            ),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(
        callback(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[]),
            &mut ncl_object::MultipleValues::new(),
        ),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
