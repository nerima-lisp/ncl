//! `MACROEXPAND` and `MACROEXPAND-1`.
//!
//! The optional environment argument is the object `&environment` receives;
//! see [`crate::environment`].

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, ThreadContext, Word,
};

use crate::environment::expand_once;

const FORM: Parameter = Parameter {
    name: BuiltinName::new("FORM"),
    ty: ParameterType::Any,
};
const ENVIRONMENT: Parameter = Parameter {
    name: BuiltinName::new("ENVIRONMENT"),
    ty: ParameterType::Any,
};

fn checked_form(args: &BuiltinArgs<'_>) -> Result<Word, ObjectError> {
    if args.len() > 2 {
        return Err(ObjectError::TypeError);
    }
    args.required(0)
}

const fn flag(expanded: bool) -> Word {
    if expanded { Word::TRUE } else { Word::NIL }
}

fn macroexpand_1(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let form = HeapRootedWord::new(ctx, checked_form(args)?)?;
    let environment = args.get(1).unwrap_or(Word::NIL);
    let expansion = expand_once(ctx, runtime, form.get(), environment)?;
    let unexpanded = form.get();
    let result = expansion.unwrap_or(unexpanded);
    values.set(&[result, flag(expansion.is_some())]);
    Ok(result)
}

fn macroexpand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let current = HeapRootedWord::new(ctx, checked_form(args)?)?;
    let environment = HeapRootedWord::new(ctx, args.get(1).unwrap_or(Word::NIL))?;
    let mut expanded = false;
    while let Some(next) = expand_once(ctx, runtime, current.get(), environment.get())? {
        current.set(next);
        expanded = true;
    }
    values.set(&[current.get(), flag(expanded)]);
    Ok(current.get())
}

/// Register `MACROEXPAND` and `MACROEXPAND-1`.
///
/// # Errors
/// Returns an object-layer error if a builtin cannot be registered.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    type Callback = fn(
        &mut ThreadContext,
        &Runtime,
        &BuiltinArgs<'_>,
        &mut MultipleValues,
    ) -> Result<Word, ObjectError>;
    let builtins: [(&str, Callback); 2] = [
        ("MACROEXPAND-1", macroexpand_1),
        ("MACROEXPAND", macroexpand),
    ];
    for (name, callback) in builtins {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(&[FORM], &[ENVIRONMENT]),
                    convention: BuiltinConvention::Adapted,
                },
                callback,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )?;
    }
    Ok(())
}
