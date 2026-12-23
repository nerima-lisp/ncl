use super::*;

/// Expand `(name operands...)` with a collection at every allocation.
fn expand_under_stress(
    name: &str,
    operands: impl FnOnce(&mut ThreadContext, &Runtime) -> Result<Vec<Word>, ObjectError>,
) -> Result<Vec<String>, ObjectError> {
    let runtime = Runtime::new()?;
    register(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut words = vec![symbol(&mut ctx, &runtime, name)?];
    words.extend(operands(&mut ctx, &runtime)?);
    let input = list(&mut ctx, &runtime, &words)?;
    let input = ncl_object::HeapRootedWord::new(&ctx, input)?;
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let callback = callback_for(name).ok_or(ObjectError::UndefinedFunction)?;
    let arguments = [input.get()];
    let expansion = callback(
        &mut ctx,
        &runtime,
        &ncl_object::BuiltinArgs::new(&arguments),
        &mut ncl_object::MultipleValues::new(),
    )?;
    let mut heads = Vec::new();
    for part in elements(&mut ctx, expansion)? {
        let head = if part.is_cons() {
            ncl_object::car(&ctx, part)?
        } else {
            part
        };
        if head.is_cons() || head == Word::NIL {
            heads.push(String::new());
            continue;
        }
        let name = ncl_object::symbol_name(&ctx, head)?;
        heads.push(
            (0..ncl_object::string_length(&ctx, name)?)
                .map(|index| ncl_object::string_ref(&ctx, name, index))
                .collect::<Result<_, _>>()?,
        );
    }
    Ok(heads)
}

#[test]
fn with_condition_restarts_protects_the_association() -> Result<(), ObjectError> {
    let heads = expand_under_stress("WITH-CONDITION-RESTARTS", |_, _| {
        Ok(vec![Word::fixnum(1), Word::NIL, Word::fixnum(2)])
    })?;
    assert_eq!(heads, ["LET", "", "ASSOCIATE-RESTARTS", "UNWIND-PROTECT"]);
    Ok(())
}

#[test]
fn time_keeps_the_values_of_its_form() -> Result<(), ObjectError> {
    let heads = expand_under_stress("TIME", |_, _| Ok(vec![Word::fixnum(1)]))?;
    assert_eq!(heads, ["LET", "", "MULTIPLE-VALUE-PROG1"]);
    Ok(())
}

#[test]
fn trace_and_untrace_expand_each_name() -> Result<(), ObjectError> {
    for name in ["TRACE", "UNTRACE"] {
        let heads = expand_under_stress(name, |ctx, runtime| {
            Ok(vec![symbol(ctx, runtime, "CAR")?])
        })?;
        assert_eq!(heads.len(), 3, "{name}: {heads:?}");
    }
    Ok(())
}
