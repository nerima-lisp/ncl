use super::*;
use crate::register;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    Ok((runtime, ctx))
}

/// Whether the macro function `operator` accepts `(operator PROBE SLOT)`
/// followed by `extra` more arguments, or no argument at all for `None`.
fn accepts(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    operator: &str,
    extra: Option<usize>,
) -> Result<bool, ObjectError> {
    let names = [(COMMON_LISP, operator), ("NCL", "PROBE"), ("NCL", "SLOT")];
    let form = intern_names(scope, runtime, names)?;
    let form = make_form(scope, runtime, &form)?;
    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, operator)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let arguments = extra.map_or_else(Vec::new, |extra| {
        std::iter::once(scope.get(form).as_word())
            .chain(std::iter::repeat_n(Word::NIL, extra))
            .collect()
    });
    let result = runtime.call_builtin(scope.context_mut(), function, &arguments);
    Ok(result.is_ok())
}

#[test]
fn the_defstruct_macro_function_takes_a_form_and_an_environment() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    for (extra, accepted) in [
        (None, false),
        (Some(0), false),
        (Some(1), true),
        (Some(2), false),
    ] {
        let result = accepts(&mut scope, &runtime, "DEFSTRUCT", extra)?;
        assert_eq!(result, accepted, "{extra:?}");
    }
    Ok(())
}
