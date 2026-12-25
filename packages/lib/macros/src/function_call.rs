use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    FunctionDesignator, FunctionObject, LambdaList, LispError, MultipleValues, ObjectError,
    ObjectType, Parameter, ParameterType, Runtime, ThreadContext, Word, car, cdr, function_name,
    symbol_function,
};

mod multiple_values;

const FUNCTION: Parameter = Parameter {
    name: BuiltinName::new("FUNCTION"),
    ty: ParameterType::FunctionDesignator,
};
const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};
const REST_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENTS"),
    ty: ParameterType::Any,
};

fn function_designator(ctx: &ThreadContext, word: Word) -> Result<FunctionDesignator, ObjectError> {
    FunctionDesignator::try_from_word(ctx, word).map_err(|_| ObjectError::TypeError)
}

/// Record `UNDEFINED-FUNCTION` for a failed call, naming a function object by its name.
fn undefined_function(ctx: &mut ThreadContext, designator: Word) -> ObjectError {
    let name = match function_designator(ctx, designator) {
        Ok(FunctionDesignator::Function(function)) => {
            match function_name(ctx, ncl_object::Function::from_word(function.as_word())) {
                Ok(name) => name,
                Err(error) => return error,
            }
        }
        Ok(FunctionDesignator::Symbol(_)) | Err(_) => designator,
    };
    ctx.set_pending_lisp_error(LispError::CellError(
        ncl_object::CellError::UndefinedFunction { name },
    ));
    ObjectError::UndefinedFunction
}

pub fn call_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
    arguments: &[Word],
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut rooted = Vec::with_capacity(arguments.len() + 1);
    rooted.push(designator);
    rooted.extend_from_slice(arguments);
    let resolved = ncl_object::with_roots(ctx, &rooted, |ctx, rooted| {
        let designator_word = **rooted.first().ok_or(ObjectError::Layout)?;
        ctx.validate_forwarding(designator_word)?;
        let designator = function_designator(ctx, designator_word).inspect_err(|_| {
            ctx.set_pending_lisp_error(LispError::TypeError {
                datum: designator_word,
                expected: ObjectType::Function,
            });
        })?;
        match designator {
            FunctionDesignator::Function(function) => {
                let name = function_name(ctx, ncl_object::Function::from_word(function.as_word()))?;
                FunctionObject::try_from(symbol_function(ctx, name)?)
                    .or(Ok(function))
                    .map(Some)
            }
            FunctionDesignator::Symbol(_) => Ok(None),
        }
    })?;
    if let Some(resolved) = resolved
        && runtime.builtin_allows_nested_evaluation(resolved)
    {
        // The nested call can move a function object, so report the rooted word.
        return ncl_object::with_heap_rooted_mut_slice(runtime, &[designator], |rooted| {
            runtime
                .call_builtin(ctx, resolved, arguments)
                .map_err(|error| {
                    if matches!(error, ObjectError::Unbound | ObjectError::UndefinedFunction) {
                        match rooted.first() {
                            Some(&designator) => undefined_function(ctx, designator),
                            None => ObjectError::Layout,
                        }
                    } else {
                        error
                    }
                })
        });
    }
    ncl_object::with_heap_rooted_mut_slice(runtime, &rooted, |rooted| {
        let designator_word = *rooted.first().ok_or(ObjectError::Layout)?;
        ctx.validate_forwarding(designator_word)?;
        let designator = match function_designator(ctx, designator_word) {
            Ok(designator) => designator,
            Err(error) => {
                ctx.set_pending_lisp_error(LispError::TypeError {
                    datum: designator_word,
                    expected: ObjectType::Function,
                });
                return Err(error);
            }
        };
        let arguments = rooted.get(1..).ok_or(ObjectError::Layout)?;
        let mut caller = BuiltinFunctionCaller;
        caller
            .call_function(
                ctx,
                runtime,
                designator,
                FunctionArguments::new(arguments),
                values,
            )
            .map_err(|error| {
                if matches!(error, ObjectError::Unbound | ObjectError::UndefinedFunction) {
                    match rooted.first() {
                        Some(&designator) => undefined_function(ctx, designator),
                        None => ObjectError::Layout,
                    }
                } else {
                    error
                }
            })
    })
}

fn funcall(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let arguments: Vec<Word> = (1..args.len())
        .filter_map(|index| args.get(index))
        .collect();
    call_designator(ctx, runtime, designator, &arguments, values)
}

fn append_list(ctx: &ThreadContext, list: Word, output: &mut Vec<Word>) -> Result<(), ObjectError> {
    let mut cursor = list;
    while cursor != Word::NIL {
        if !cursor.is_cons() {
            return Err(ObjectError::TypeError);
        }
        output.push(car(ctx, cursor)?);
        cursor = cdr(ctx, cursor)?;
    }
    Ok(())
}

fn apply(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let supplied: Vec<Word> = (0..args.len())
        .filter_map(|index| args.get(index))
        .collect();
    if supplied.len() < 2 {
        return Err(ObjectError::TypeError);
    }
    let last = *supplied.last().ok_or(ObjectError::TypeError)?;
    let mut arguments = supplied[1..supplied.len() - 1].to_vec();
    append_list(ctx, last, &mut arguments)?;
    call_designator(ctx, runtime, designator, &arguments, values)
}

/// Register the function-calling builtins owned by this crate.
///
/// # Errors
/// Returns an object-layer error if either builtin cannot be registered.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("FUNCALL")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(&[FUNCTION], REST_ARGUMENT),
                convention: BuiltinConvention::Adapted,
            },
            funcall,
            |args| Ok(args.as_slice().to_vec()),
        )
        .with_nested_evaluation(),
    )?;
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("APPLY")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(&[FUNCTION, ARGUMENT], REST_ARGUMENT),
                convention: BuiltinConvention::Adapted,
            },
            apply,
            |args| Ok(args.as_slice().to_vec()),
        )
        .with_nested_evaluation(),
    )?;
    multiple_values::register(ctx, runtime)?;
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "unit tests assert on callback and multiple-value results from valid test functions"
)]
#[path = "function_call/tests_call_designator.rs"]
mod tests;
