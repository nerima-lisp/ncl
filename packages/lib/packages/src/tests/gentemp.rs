use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_string,
    set_symbol_value, string_length, string_ref, symbol_name, symbol_package, symbol_value,
};

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime)?;
    Ok((runtime, ctx))
}

fn common_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let common = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(common).intern(ctx, runtime, name)?.0)
}

fn gentemp(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", "GENTEMP")
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, args)
}

/// The number after the one-letter prefix of a generated name.
fn suffix(ctx: &mut ThreadContext, symbol: Word, prefix: char) -> Result<u64, ObjectError> {
    let name = symbol_name(ctx, symbol)?;
    let text = (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()?;
    text.strip_prefix(prefix)
        .and_then(|digits| digits.parse().ok())
        .ok_or(ObjectError::TypeError)
}

#[test]
fn gentemp_interns_in_the_current_package_and_keeps_the_gensym_counter() -> Result<(), ObjectError>
{
    let (runtime, mut ctx) = fixture()?;
    let counter = common_symbol(&mut ctx, &runtime, "*GENSYM-COUNTER*")?;
    set_symbol_value(&mut ctx, counter, Word::fixnum(41))?;
    let current = common_symbol(&mut ctx, &runtime, "*PACKAGE*")?;
    let package = runtime.ensure_package(&mut ctx, "GENTEMP-CURRENT")?;
    set_symbol_value(&mut ctx, current, package)?;

    let symbol = gentemp(&mut ctx, &runtime, &[])?;
    assert_eq!(symbol_package(&ctx, symbol)?, package);
    suffix(&mut ctx, symbol, 'T')?;
    assert_eq!(symbol_value(&ctx, counter)?, Word::fixnum(41));
    Ok(())
}

#[test]
fn gentemp_skips_names_that_are_already_accessible() -> Result<(), ObjectError> {
    const TAKEN: u64 = 200;
    let (runtime, mut ctx) = fixture()?;
    let package = runtime.ensure_package(&mut ctx, "GENTEMP-TAKEN")?;
    let prefix = make_string(&mut ctx, &runtime, &['X'])?;
    let first = gentemp(&mut ctx, &runtime, &[prefix, package])?;
    let first = suffix(&mut ctx, first, 'X')?;
    for number in first + 1..=first + TAKEN {
        Package::from_word(package).intern(&mut ctx, &runtime, &format!("X{number}"))?;
    }
    let next = gentemp(&mut ctx, &runtime, &[prefix, package])?;
    assert!(suffix(&mut ctx, next, 'X')? > first + TAKEN);
    Ok(())
}

#[test]
fn gentemp_rejects_an_argument_that_designates_no_package() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let prefix = make_string(&mut ctx, &runtime, &['X'])?;
    assert_eq!(
        gentemp(&mut ctx, &runtime, &[prefix, Word::fixnum(7)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
