use super::*;

#[test]
fn declaration_stays_in_lambda_body() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let variable = symbol(&mut ctx, &runtime, "X")?;
    let variables = list(&mut ctx, &runtime, &[variable])?;
    let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
    let declaration = list(&mut ctx, &runtime, &[declare])?;
    let values = HeapRootedWords::new(&ctx, &[variables, Word::NIL, declaration, variable])?;
    let expansion = expand(&mut ctx, &runtime, values.as_slice())?;
    let call = elements(&mut ctx, expansion)?;
    let lambda = elements(&mut ctx, call[1])?;
    assert_eq!(&lambda[2..], &[declaration, variable]);
    Ok(())
}
