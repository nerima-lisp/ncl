use crate::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, LambdaList, LispError, LispErrorConverter,
    MultipleValues, ObjectError, Parameter, ParameterType, ProgramError, Runtime, ThreadContext,
    Word,
};

const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};
const ONE: &[Parameter] = &[ARGUMENT];
const ODD_KEYWORDS: usize = 1000;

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

#[expect(
    clippy::unnecessary_wraps,
    reason = "the registration signature is fallible even when this callback cannot fail"
)]
fn signal_end_of_file(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    ctx.set_pending_lisp_error(LispError::EndOfFile);
    Ok(Word::NIL)
}

fn encode_bounds(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    let encoded = match error {
        LispError::ProgramError(ProgramError::WrongNumberOfArguments { minimum, maximum }) => {
            minimum * 10 + maximum.unwrap_or(9)
        }
        LispError::ProgramError(ProgramError::OddKeywordArguments) => ODD_KEYWORDS,
        _ => return Err(ObjectError::Unsupported),
    };
    i64::try_from(encoded)
        .map(Word::fixnum)
        .map_err(|_| ObjectError::Layout)
}

const fn failing_converter(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _error: LispError,
) -> Result<Word, ObjectError> {
    Err(ObjectError::Unsupported)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the registration signature is fallible even when this callback cannot fail"
)]
const fn converter_with_object_error(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _error: LispError,
) -> Result<Word, ObjectError> {
    ctx.set_pending(ObjectError::ControlError);
    Ok(Word::NIL)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the registration signature is fallible even when this callback cannot fail"
)]
fn converter_with_native_error(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _error: LispError,
) -> Result<Word, ObjectError> {
    ctx.thread
        .set_native_error(ncl_sys::NativeError::NullThread {
            operation: ncl_sys::NativeOperation::Car,
        });
    Ok(Word::NIL)
}

fn nested(
    converter: Option<LispErrorConverter>,
    lambda_list: LambdaList,
    callback: crate::RustBuiltin,
) -> Result<(Runtime, ThreadContext, FunctionObject), ObjectError> {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    if let Some(converter) = converter {
        runtime.register_lisp_error_converter(converter);
    }
    let descriptor = Builtin {
        lambda_list,
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    let function = runtime.register_builtin(
        &mut context,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("NESTED")),
        BuiltinImplementation::direct(descriptor, callback).with_nested_evaluation(),
    )?;
    Ok((runtime, context, function))
}

#[test]
fn nested_builtin_accepts_exactly_the_declared_argument_counts() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = nested(
        Some(encode_bounds),
        LambdaList::with_optional(ONE, ONE),
        count_arguments,
    )?;
    for (count, accepted) in [(0, false), (1, true), (2, true), (3, false)] {
        context.set_values(&[Word::TRUE]);
        let result = runtime.call_builtin(&mut context, function, &vec![Word::NIL; count]);
        if accepted {
            assert_eq!(result.map(Word::as_fixnum), Ok(i64::try_from(count).ok()));
            assert_eq!(context.take_pending_condition(), None);
        } else {
            assert_eq!(result, Err(ObjectError::TypeError));
            assert_eq!(context.take_pending_condition(), Some(Word::fixnum(12)));
            assert!(context.values().is_empty());
        }
    }
    Ok(())
}

#[test]
fn nested_builtin_with_rest_has_no_upper_bound() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = nested(
        Some(encode_bounds),
        LambdaList::with_rest(ONE, ARGUMENT),
        count_arguments,
    )?;
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(context.take_pending_condition(), Some(Word::fixnum(19)));
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[Word::NIL; 8]),
        Ok(Word::fixnum(8))
    );
    Ok(())
}

#[test]
fn argument_count_rejection_reports_converter_failures() -> Result<(), ObjectError> {
    let cases: [(Option<LispErrorConverter>, ObjectError); 4] = [
        (None, ObjectError::TypeError),
        (Some(failing_converter), ObjectError::Unsupported),
        (Some(converter_with_object_error), ObjectError::ControlError),
        (Some(converter_with_native_error), ObjectError::Layout),
    ];
    for (converter, expected) in cases {
        let (runtime, mut context, function) =
            nested(converter, LambdaList::fixed(ONE), count_arguments)?;
        assert_eq!(
            runtime.call_builtin(&mut context, function, &[]),
            Err(expected)
        );
    }
    Ok(())
}

#[test]
fn nested_callback_error_reports_converter_failure() -> Result<(), ObjectError> {
    let (runtime, mut context, function) = nested(
        Some(failing_converter),
        LambdaList::fixed(ONE),
        signal_end_of_file,
    )?;
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[Word::NIL]),
        Err(ObjectError::Unsupported)
    );
    Ok(())
}

#[test]
fn direct_callback_error_reports_converter_failure() -> Result<(), ObjectError> {
    let (runtime, mut context, _) = nested(
        Some(failing_converter),
        LambdaList::fixed(ONE),
        count_arguments,
    )?;
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(ONE),
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    let function = runtime.register_builtin(
        &mut context,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("DIRECT")),
        BuiltinImplementation::direct(descriptor, signal_end_of_file),
    )?;
    context.set_values(&[Word::TRUE]);
    assert_eq!(
        runtime.call_builtin(&mut context, function, &[Word::NIL]),
        Err(ObjectError::Unsupported)
    );
    assert!(context.values().is_empty());
    Ok(())
}

#[test]
fn keyword_arguments_are_unbounded_but_must_come_in_pairs() -> Result<(), ObjectError> {
    for lambda_list in [
        LambdaList::with_keys(ONE, ONE, false),
        LambdaList::with_keys(ONE, &[], true),
    ] {
        let (runtime, mut context, function) =
            nested(Some(encode_bounds), lambda_list, count_arguments)?;
        for (count, rejection) in [
            (0, Some(19)),
            (1, None),
            (2, Some(ODD_KEYWORDS)),
            (3, None),
            (9, None),
        ] {
            let result = runtime.call_builtin(&mut context, function, &vec![Word::NIL; count]);
            if let Some(code) = rejection {
                assert_eq!(result, Err(ObjectError::TypeError));
                assert_eq!(
                    context.take_pending_condition().and_then(Word::as_fixnum),
                    i64::try_from(code).ok()
                );
            } else {
                assert_eq!(result.map(Word::as_fixnum), Ok(i64::try_from(count).ok()));
            }
        }
    }
    Ok(())
}
