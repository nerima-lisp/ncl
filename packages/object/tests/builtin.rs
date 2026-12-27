//! Integration tests for built-in registration, calling, and arity behavior.

use ncl_object::package::Package;
use ncl_object::typed::FunctionDesignator;
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, Parameter, ParameterType,
    ProgramError, Runtime, ThreadContext, make_closure, make_code_object, make_cons,
};
use ncl_sys::Word;

fn add_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ncl_object::ObjectError> {
    values.set(&[Word::fixnum(99), Word::fixnum(100)]);
    let left = args
        .required(0)?
        .as_fixnum()
        .ok_or(ncl_object::ObjectError::TypeError)?;
    let right = args
        .required(1)?
        .as_fixnum()
        .ok_or(ncl_object::ObjectError::TypeError)?;
    Ok(Word::fixnum(left + right))
}

fn optional_empty_values_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ncl_object::ObjectError> {
    if args.required(0)? == Word::TRUE {
        values.set(&[]);
    }
    Ok(Word::fixnum(7))
}

fn keyword_adapter(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ncl_object::ObjectError> {
    if args.len() == 2 {
        Ok(vec![args.required(1)?, args.required(0)?])
    } else {
        Err(ncl_object::ObjectError::TypeError)
    }
}

const TEST_ID: BuiltinIdentifier =
    BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ADD"));
const ADAPTED_ID: BuiltinIdentifier =
    BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("ADAPTED"));
const EMPTY_VALUES_ID: BuiltinIdentifier =
    BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("EMPTY-VALUES"));
const EMPTY_PARAMETER: &[Parameter] = &[Parameter {
    name: BuiltinName::new("EMPTY"),
    ty: ParameterType::Any,
}];

const REQUIRED_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("LEFT"),
        ty: ParameterType::Fixnum,
    },
    Parameter {
        name: BuiltinName::new("RIGHT"),
        ty: ParameterType::Fixnum,
    },
];
const KEY_PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("LEFT"),
        ty: ParameterType::Fixnum,
    },
    Parameter {
        name: BuiltinName::new("RIGHT"),
        ty: ParameterType::Fixnum,
    },
];

#[test]
fn registration_preserves_lambda_list_during_gc() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime
        .ensure_package(&mut ctx, "NCL-TEST")
        .expect("package");
    Package::from_word(package)
        .intern(&mut ctx, &runtime, "ADD")
        .expect("intern");
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .expect("register builtin under GC stress");
    let lambda =
        ncl_object::function_lambda_list(&ctx, ncl_object::Function::from_word(function.as_word()))
            .expect("read lambda list");
    ctx.validate_forwarding(lambda)
        .expect("current lambda list");
    assert_eq!(
        ncl_object::string_length(&ctx, lambda).expect("lambda string length"),
        9
    );
    for (index, expected) in "LEFTRIGHT".chars().enumerate() {
        assert_eq!(
            ncl_object::string_ref(&ctx, lambda, index).expect("lambda character"),
            expected
        );
    }
    Ok(())
}

fn arity_error_converter(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    match error {
        LispError::ProgramError(ProgramError::WrongNumberOfArguments { minimum, maximum }) => {
            let encoded = minimum
                .checked_mul(10)
                .and_then(|value| value.checked_add(maximum.unwrap_or(0)))
                .and_then(|value| i64::try_from(value).ok())
                .ok_or(ObjectError::Layout)?;
            Ok(Word::fixnum(encoded))
        }
        _ => panic!("unexpected Lisp error: {error:?}"),
    }
}

#[test]
fn registered_builtin_has_a_function_object_and_rust_call_boundary() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let implementation = BuiltinImplementation::direct(descriptor, add_builtin);
    let entry = implementation.entry;
    let function = runtime
        .register_builtin(&mut ctx, TEST_ID, implementation)
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    assert_eq!(
        runtime.function(&mut ctx, "NCL-TEST", "ADD"),
        Some(function.as_word())
    );
    let function_object = function;
    assert_eq!(
        ncl_object::FunctionObject::try_from(function_object.as_word()),
        Ok(function_object)
    );
    assert_eq!(
        ncl_object::function_entry(
            &ctx,
            ncl_object::Function::from_word(function_object.as_word())
        ),
        Ok(entry)
    );
    assert_eq!(
        ncl_object::FunctionObject::try_from(Word::NIL),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(2), Word::fixnum(3)]),
        Ok(Word::fixnum(5))
    );
    assert_eq!(ctx.values(), &[Word::fixnum(99), Word::fixnum(100)]);
}

#[test]
fn a_native_entry_is_replaced_only_for_a_registered_builtin() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert_eq!(
        runtime.set_builtin_entry(&ctx, TEST_ID, 64),
        Err(ObjectError::Unbound)
    );
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let implementation = BuiltinImplementation::direct(descriptor, add_builtin);
    let function = runtime.register_builtin(&mut ctx, TEST_ID, implementation)?;
    let entry_of = |ctx: &ThreadContext| {
        ncl_object::function_entry(ctx, ncl_object::Function::from_word(function.as_word()))
    };
    runtime.set_builtin_entry(&ctx, TEST_ID, 64)?;
    assert_eq!(entry_of(&ctx), Ok(64));
    assert_eq!(
        runtime.set_builtin_entry(&ctx, TEST_ID, usize::MAX),
        Err(ObjectError::Layout)
    );
    assert_eq!(entry_of(&ctx), Ok(64));
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(2), Word::fixnum(3)]),
        Ok(Word::fixnum(5))
    );
    Ok(())
}

#[test]
fn builtin_registry_follows_function_relocation() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    let mut function_word = function.as_word();
    let token = ncl_object::push_root(&mut ctx, &mut function_word);
    ctx.collect(true)
        .unwrap_or_else(|error| panic!("collection: {error:?}"));
    let relocated = ncl_object::FunctionObject::try_from(function_word)
        .unwrap_or_else(|error| panic!("relocated function: {error:?}"));
    assert_eq!(
        runtime.builtin_descriptor(&ctx, relocated),
        Some(descriptor)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, relocated, &[Word::fixnum(2), Word::fixnum(3)]),
        Ok(Word::fixnum(5))
    );
    assert!(ncl_object::pop_root(&mut ctx, token));
}

#[test]
fn builtin_image_resolution_uses_latest_registration_and_rejects_stale_metadata() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let first = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("first builtin: {error:?}"));
    let name = ncl_object::function_name(&ctx, ncl_object::Function::from_word(first.as_word()))
        .unwrap_or_else(|error| panic!("function name: {error:?}"));

    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, name, "NCL-TEST", "ADD"),
        Some(first)
    );
    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, name, "NCL-TEST", "MISSING"),
        None
    );
    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, Word::NIL, "NCL-TEST", "ADD"),
        None
    );

    let latest = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("latest builtin: {error:?}"));
    assert_ne!(first, latest);
    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, name, "NCL-TEST", "ADD"),
        Some(latest)
    );

    ctx.write_object_slot(
        latest.as_word(),
        ncl_object::function_offset::BUILTIN_INDEX,
        Word::fixnum(0),
    )
    .unwrap_or_else(|error| panic!("corrupt builtin index: {error:?}"));
    assert_eq!(
        runtime.registered_builtin_for_image(&ctx, name, "NCL-TEST", "ADD"),
        None
    );
    assert_eq!(runtime.builtin_descriptor(&ctx, latest), None);
}

#[test]
fn builtin_lookup_does_not_read_closure_captures_as_indices() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL)
        .unwrap_or_else(|error| panic!("code: {error:?}"));
    let closure = make_closure(
        &mut ctx,
        &runtime,
        0,
        Word::NIL,
        Word::NIL,
        code,
        &[Word::fixnum(0)],
    )
    .unwrap_or_else(|error| panic!("closure: {error:?}"));
    let closure = ncl_object::FunctionObject::try_from(closure.as_word())
        .unwrap_or_else(|error| panic!("function object: {error:?}"));
    assert_eq!(runtime.builtin_descriptor(&ctx, closure), None);
}

#[test]
fn adapted_builtin_reorders_keyword_payload_before_rust_call() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::new(&[], &[], None, KEY_PARAMETERS, false),
        convention: BuiltinConvention::Adapted,
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            ADAPTED_ID,
            BuiltinImplementation::adapted(descriptor, add_builtin, keyword_adapter),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(3), Word::fixnum(2)]),
        Ok(Word::fixnum(5))
    );
}
#[test]
fn builtin_function_caller_preserves_multiple_values() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    let mut caller = BuiltinFunctionCaller;
    let mut values = MultipleValues::new();
    let result = caller.call_function(
        &mut ctx,
        &runtime,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&[Word::fixnum(2), Word::fixnum(3)]),
        &mut values,
    );
    assert_eq!(result, Ok(Word::fixnum(5)));
    assert_eq!(values.as_slice(), &[Word::fixnum(99), Word::fixnum(100)]);
}

#[test]
fn multiple_values_tracks_explicit_empty_and_nonempty_results() {
    let mut values = MultipleValues::new();
    assert!(!values.is_explicit());

    values.set(&[]);
    assert!(values.is_explicit());
    assert!(values.is_empty());

    values.clear();
    assert!(!values.is_explicit());

    values.set(&[Word::fixnum(1)]);
    assert!(values.is_explicit());
    assert_eq!(values.as_slice(), &[Word::fixnum(1)]);

    values.set(&[Word::fixnum(1), Word::fixnum(2)]);
    assert!(values.is_explicit());
    assert_eq!(values.as_slice(), &[Word::fixnum(1), Word::fixnum(2)]);
}

#[test]
fn builtin_function_caller_preserves_unset_and_explicit_empty_results() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(EMPTY_PARAMETER),
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            EMPTY_VALUES_ID,
            BuiltinImplementation::direct(descriptor, optional_empty_values_builtin),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));
    let mut caller = BuiltinFunctionCaller;
    let mut values = MultipleValues::new();

    assert_eq!(
        caller.call_function(
            &mut ctx,
            &runtime,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[Word::NIL]),
            &mut values,
        ),
        Ok(Word::fixnum(7))
    );
    assert!(!values.is_explicit());
    assert_eq!(ctx.values(), &[Word::fixnum(7)]);

    assert_eq!(
        caller.call_function(
            &mut ctx,
            &runtime,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[Word::TRUE]),
            &mut values,
        ),
        Ok(Word::fixnum(7))
    );
    assert!(values.is_explicit());
    assert!(values.is_empty());
    assert!(ctx.values().is_empty());
}

#[test]
fn runtime_registers_and_executes_keyword_builtins() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let keyword_package = runtime
        .find_package(&ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("KEYWORD package missing"));
    let (keyword, _) = Package::from_word(keyword_package)
        .intern(&mut ctx, &runtime, "VALUE")
        .unwrap_or_else(|error| panic!("intern keyword: {error:?}"));
    let value = make_cons(&mut ctx, &runtime, Word::fixnum(42), Word::NIL)
        .unwrap_or_else(|error| panic!("make value tail: {error:?}"));
    let arguments = make_cons(&mut ctx, &runtime, keyword, value)
        .unwrap_or_else(|error| panic!("make argument list: {error:?}"));

    let value = runtime
        .function(&mut ctx, "NCL-EXT", "KEYWORD-VALUE")
        .and_then(|word| ncl_object::FunctionObject::try_from(word).ok())
        .unwrap_or_else(|| panic!("KEYWORD-VALUE not registered"));
    let supplied = runtime
        .function(&mut ctx, "NCL-EXT", "KEYWORD-SUPPLIED-P")
        .and_then(|word| ncl_object::FunctionObject::try_from(word).ok())
        .unwrap_or_else(|| panic!("KEYWORD-SUPPLIED-P not registered"));
    assert_eq!(
        runtime.call_builtin(&mut ctx, value, &[arguments, keyword]),
        Ok(Word::fixnum(42))
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, supplied, &[arguments, keyword]),
        Ok(Word::TRUE)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, value, &[Word::NIL, keyword]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, supplied, &[Word::NIL, keyword]),
        Ok(Word::NIL)
    );
}

#[test]
fn keyword_checker_applies_lambda_and_call_allow_other_keys_rules() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let keyword_package = runtime
        .find_package(&ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("KEYWORD package missing"));
    let (known, _) = Package::from_word(keyword_package)
        .intern(&mut ctx, &runtime, "KNOWN")
        .unwrap_or_else(|error| panic!("intern known keyword: {error:?}"));
    let (unknown, _) = Package::from_word(keyword_package)
        .intern(&mut ctx, &runtime, "UNKNOWN")
        .unwrap_or_else(|error| panic!("intern unknown keyword: {error:?}"));
    let (allow, _) = Package::from_word(keyword_package)
        .intern(&mut ctx, &runtime, "ALLOW-OTHER-KEYS")
        .unwrap_or_else(|error| panic!("intern allow keyword: {error:?}"));
    let checker = runtime
        .function(&mut ctx, "NCL-EXT", "CHECK-KEYWORDS")
        .and_then(|word| ncl_object::FunctionObject::try_from(word).ok())
        .unwrap_or_else(|| panic!("CHECK-KEYWORDS not registered"));
    let known_value = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)
        .unwrap_or_else(|error| panic!("make known value: {error:?}"));
    let known_arguments = make_cons(&mut ctx, &runtime, known, known_value)
        .unwrap_or_else(|error| panic!("make known arguments: {error:?}"));
    let unknown_value = make_cons(&mut ctx, &runtime, Word::fixnum(2), Word::NIL)
        .unwrap_or_else(|error| panic!("make unknown value: {error:?}"));
    let unknown_arguments = make_cons(&mut ctx, &runtime, unknown, unknown_value)
        .unwrap_or_else(|error| panic!("make unknown arguments: {error:?}"));
    let allow_value = make_cons(&mut ctx, &runtime, Word::TRUE, unknown_arguments)
        .unwrap_or_else(|error| panic!("make allow value: {error:?}"));
    let allow_arguments = make_cons(&mut ctx, &runtime, allow, allow_value)
        .unwrap_or_else(|error| panic!("make allow arguments: {error:?}"));
    let allow_and_unknown = allow_arguments;
    let odd_arguments = make_cons(&mut ctx, &runtime, known, Word::NIL)
        .unwrap_or_else(|error| panic!("make odd arguments: {error:?}"));

    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[known_arguments, Word::NIL, known]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[unknown_arguments, Word::NIL, known]),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[unknown_arguments, Word::TRUE, known]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[allow_and_unknown, Word::NIL, known]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[odd_arguments, Word::NIL, known]),
        Err(ncl_object::ObjectError::TypeError)
    );

    let indicator_value = make_cons(&mut ctx, &runtime, Word::fixnum(4), Word::NIL)
        .unwrap_or_else(|error| panic!("make indicator value: {error:?}"));
    let indicator_arguments = make_cons(&mut ctx, &runtime, Word::fixnum(3), indicator_value)
        .unwrap_or_else(|error| panic!("make indicator arguments: {error:?}"));
    for allow_other_keys in [Word::NIL, Word::TRUE] {
        assert_eq!(
            runtime.call_builtin(
                &mut ctx,
                checker,
                &[indicator_arguments, allow_other_keys, known]
            ),
            Err(ncl_object::ObjectError::TypeError)
        );
    }
    assert_eq!(
        runtime.call_builtin(&mut ctx, checker, &[Word::fixnum(3), Word::NIL, known]),
        Err(ncl_object::ObjectError::TypeError)
    );
}
#[test]
fn builtin_arity_mismatch_records_a_program_error() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    runtime.register_lisp_error_converter(arity_error_converter);
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let function = runtime
        .register_builtin(
            &mut ctx,
            TEST_ID,
            BuiltinImplementation::direct(descriptor, add_builtin),
        )
        .unwrap_or_else(|error| panic!("builtin: {error:?}"));

    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[Word::fixnum(2)]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            function,
            &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
        ),
        Err(ObjectError::TypeError)
    );
}

fn cars_after_a_collection(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    ctx.collect(true)?;
    let left = ncl_object::car(ctx, args.required(0)?)?;
    let right = ncl_object::car(ctx, args.required(1)?)?;
    values.set(&[left, right]);
    Ok(left)
}

#[test]
fn arguments_follow_a_collection_inside_the_builtin() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let descriptor = Builtin {
        lambda_list: LambdaList::new(REQUIRED_PARAMETERS, &[], None, &[], false),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    let (one, two) = (Word::fixnum(1), Word::fixnum(2));
    for (implementation, expected) in [
        (
            BuiltinImplementation::direct(descriptor, cars_after_a_collection),
            [one, two],
        ),
        (
            BuiltinImplementation::adapted(descriptor, cars_after_a_collection, keyword_adapter),
            [two, one],
        ),
    ] {
        let function = runtime.register_builtin(&mut ctx, TEST_ID, implementation)?;
        let function = HeapRootedWord::new(&ctx, function.as_word())?;
        let left = make_cons(&mut ctx, &runtime, one, Word::NIL)?;
        let left = HeapRootedWord::new(&ctx, left)?;
        let right = make_cons(&mut ctx, &runtime, two, Word::NIL)?;
        let right = HeapRootedWord::new(&ctx, right)?;
        let callee = ncl_object::FunctionObject::try_from(function.get())?;
        assert_eq!(
            runtime.call_builtin(&mut ctx, callee, &[left.get(), right.get()]),
            Ok(expected[0])
        );
        assert_eq!(ctx.values(), &expected);

        let mut values = MultipleValues::new();
        let callee = ncl_object::FunctionObject::try_from(function.get())?;
        let result = BuiltinFunctionCaller.call_function(
            &mut ctx,
            &runtime,
            FunctionDesignator::Function(callee),
            FunctionArguments::new(&[left.get(), right.get()]),
            &mut values,
        );
        assert_eq!(result, Ok(expected[0]));
        assert_eq!(values.as_slice(), &expected);
    }
    Ok(())
}
