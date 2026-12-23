use crate::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError,
    Parameter, ParameterType, Runtime, ThreadContext, Word,
};

const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};

fn count_arguments(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(
        i64::try_from(args.len()).map_err(|_| ObjectError::Layout)?,
    ))
}

fn reject_empty(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    if args.is_empty() {
        Err(ObjectError::Unsupported)
    } else {
        Ok(args.as_slice().to_vec())
    }
}

fn adapted() -> Result<(Runtime, ThreadContext, FunctionObject), ObjectError> {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(&[], ARGUMENT),
        convention: BuiltinConvention::Direct(Arity::exact(0)),
    };
    let function = runtime.register_builtin(
        &mut context,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ADAPTED")),
        BuiltinImplementation::adapted(descriptor, count_arguments, reject_empty),
    )?;
    Ok((runtime, context, function))
}

#[test]
fn keyword_adapter_failure_clears_the_values() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = adapted()?;
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[Word::NIL]),
        Ok(Word::fixnum(1))
    );
    context.set_values(&[Word::TRUE]);
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[]),
        Err(ObjectError::Unsupported)
    );
    assert!(context.values().is_empty());
    Ok(())
}

#[test]
fn a_pending_native_error_stops_dispatch() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = adapted()?;
    context
        .thread
        .set_native_error(ncl_sys::NativeError::NullThread {
            operation: ncl_sys::NativeOperation::Car,
        });
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[Word::NIL]),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn dispatch_without_an_implementation_is_unbound() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = adapted()?;
    assert_eq!(
        runtime.call_registered_builtin_with_implementation(
            &mut context,
            function,
            &[],
            &mut MultipleValues::new(),
            None,
        ),
        Err(ObjectError::Unbound)
    );
    Ok(())
}
