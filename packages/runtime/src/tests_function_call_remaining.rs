use super::*;

#[test]
fn runtime_function_caller_preserves_unset_and_explicit_empty_results() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let function = register_empty_values_builtin(&mut runtime);
    let mut caller = RuntimeFunctionCaller;
    let mut values = MultipleValues::new();

    assert_eq!(
        caller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[Word::NIL]),
            &mut values,
        ),
        Ok(Word::fixnum(7))
    );
    assert!(!values.is_explicit());
    assert_eq!(runtime.context.values(), &[Word::fixnum(7)]);

    assert_eq!(
        caller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[Word::TRUE]),
            &mut values,
        ),
        Ok(Word::fixnum(7))
    );
    assert!(values.is_explicit());
    assert!(values.is_empty());
    assert!(runtime.context.values().is_empty());
}

#[test]
fn successful_registered_builtin_clears_reused_values_buffer() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let function = register_builtin(&mut runtime);
    let arguments = [Word::fixnum(2), Word::fixnum(3)];
    let mut caller = RuntimeFunctionCaller;
    let mut values = MultipleValues::new();
    values.set(&[Word::fixnum(7), Word::fixnum(8)]);

    assert_eq!(
        caller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&arguments),
            &mut values,
        ),
        Ok(Word::fixnum(5))
    );
    assert!(values.is_empty());
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn calls_a_published_simple_fun_through_the_native_abi() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    #[cfg(target_arch = "x86_64")]
    let machine_code = [
        0xb8, 0x54, 0, 0, 0, // mov eax, (42 << 1)
        0xba, 1, 0, 0, 0,    // mov edx, 1
        0xc3, // ret
    ];
    #[cfg(target_arch = "aarch64")]
    let machine_code = [
        0x80, 0x0a, 0x80, 0xd2, // mov x0, #84
        0x21, 0x00, 0x80, 0xd2, // mov x1, #1
        0xc0, 0x03, 0x5f, 0xd6, // ret
    ];
    let mut native = ncl_sys::alloc_code(machine_code.len()).unwrap();
    ncl_sys::write_code(&mut native, 0, &machine_code).unwrap();
    ncl_sys::publish_code(&mut native).unwrap();
    let code = make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        machine_code.len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("code object: {error:?}"));
    let closure = make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )
    .unwrap_or_else(|error| panic!("closure: {error:?}"));
    let function = ncl_object::FunctionObject::try_from(closure.as_word())
        .unwrap_or_else(|error| panic!("function object: {error:?}"));
    let mut caller = RuntimeFunctionCaller;
    let mut values = MultipleValues::new();

    assert_eq!(
        caller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[]),
            &mut values,
        ),
        Ok(Word::fixnum(42))
    );
    assert_eq!(values.as_slice(), &[Word::fixnum(42)]);
}

fn expect_ok<T, E: std::fmt::Debug>(result: Result<T, E>, what: &str) -> T {
    result.unwrap_or_else(|error| panic!("{what}: {error:?}"))
}

fn collect_after_registering_stale_macro(runtime: &std::sync::Arc<ncl_object::Runtime>) -> u64 {
    let setup_runtime = std::sync::Arc::clone(runtime);
    let stale_function_bits = expect_ok(
        std::thread::spawn(move || {
            let mut setup = ncl_object::ThreadContext::new();
            expect_ok(setup.register(&setup_runtime), "register setup context");
            let function = expect_ok(
                setup_runtime.register_builtin(
                    &mut setup,
                    ncl_object::BuiltinIdentifier::new(
                        ncl_object::BuiltinPackage::NclTest,
                        ncl_object::BuiltinName::new("STALE-MACRO"),
                    ),
                    ncl_object::BuiltinImplementation::direct(
                        ncl_object::Builtin {
                            lambda_list: ncl_object::LambdaList::fixed(&[]),
                            convention: ncl_object::BuiltinConvention::Direct(
                                ncl_object::Arity::exact(0),
                            ),
                        },
                        stale_macro_target,
                    ),
                ),
                "register stale macro",
            );
            !function.as_word().bits()
        })
        .join(),
        "setup thread",
    );

    let collection_runtime = std::sync::Arc::clone(runtime);
    expect_ok(
        std::thread::spawn(move || {
            let mut collector = ncl_object::ThreadContext::new();
            expect_ok(
                collector.register(&collection_runtime),
                "register collector context",
            );
            collector
                .thread_access()
                .set_conservative_scan_for_test(false);
            expect_ok(collector.collect(true), "full collection");
        })
        .join(),
        "collector thread",
    );
    stale_function_bits
}

#[test]
fn macro_call_rejects_a_forwarded_function_under_strict_forwarding() {
    let runtime = std::sync::Arc::new(expect_ok(ncl_object::Runtime::new(), "runtime"));
    let stale_function_bits = collect_after_registering_stale_macro(&runtime);

    let mut caller = ncl_object::ThreadContext::new();
    expect_ok(caller.register(&runtime), "register caller context");
    let stale_word = Word::from_bits(!stale_function_bits);
    let current_function = expect_ok(
        runtime
            .function(&mut caller, "NCL-TEST", "STALE-MACRO")
            .ok_or("missing stale macro builtin"),
        "current function",
    );
    assert_ne!(current_function, stale_word);
    let stale_function = expect_ok(
        FunctionObject::try_from(stale_word),
        "stale function object",
    );
    let (symbol, _) = expect_ok(
        Package::from_word(expect_ok(
            runtime
                .find_package(&caller, "NCL-TEST")
                .ok_or("missing package"),
            "NCL-TEST package",
        ))
        .intern(&mut caller, &runtime, "STALE-CELL"),
        "intern stale cell symbol",
    );
    expect_ok(
        caller.write_object_slot(symbol, ncl_object::symbol_offset::FUNCTION, stale_word),
        "write stale function cell",
    );
    caller.set_strict_forwarding(true);

    let entry_codes = std::collections::BTreeMap::<usize, (Box<Word>, ncl_sys::RootToken)>::new();
    let violation = Err(ncl_object::ObjectError::ForwardingViolation);
    assert_eq!(
        crate::support::call_macro_function(
            &mut caller,
            &runtime,
            stale_function,
            &[],
            &entry_codes
        ),
        violation
    );
    let mut values = MultipleValues::new();
    let mut function_caller = RuntimeFunctionCaller;
    assert_eq!(
        function_caller.call_function(
            &mut caller,
            &runtime,
            FunctionDesignator::Function(stale_function),
            FunctionArguments::new(&[]),
            &mut values,
        ),
        violation
    );
    assert_eq!(
        function_caller.call_function(
            &mut caller,
            &runtime,
            FunctionDesignator::Symbol(ncl_object::typed::Symbol::from_word(symbol)),
            FunctionArguments::new(&[]),
            &mut values,
        ),
        violation
    );
    assert_eq!(
        runtime.call_builtin_from_generated_code(&mut caller, stale_function, &[]),
        violation
    );
    let current_function = expect_ok(
        FunctionObject::try_from(current_function),
        "current function object",
    );
    assert_eq!(
        runtime.call_builtin_from_generated_code(&mut caller, current_function, &[]),
        Ok(Word::NIL)
    );
}

#[test]
fn macro_function_call_roots_rest_arguments_through_collection() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    runtime
        .eval(
            "(defun ncl-runtime-rest-argument-test \
                (first second third fourth fifth) \
                (progn (cons 0 nil) fifth))",
        )
        .unwrap_or_else(|error| panic!("compiled function: {error:?}"));
    let fifth = ncl_object::make_cons(
        &mut runtime.context,
        &runtime.object,
        Word::fixnum(42),
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("fifth argument: {error:?}"));
    let fifth = ncl_object::HeapRootedWord::new(&runtime.context, fifth)
        .unwrap_or_else(|error| panic!("root fifth argument: {error:?}"));
    let package = runtime
        .object
        .find_package(&runtime.context, "COMMON-LISP-USER")
        .unwrap_or_else(|| panic!("missing user package"));
    let (symbol, _) = ncl_object::Package::from_word(package)
        .intern(
            &mut runtime.context,
            &runtime.object,
            "NCL-RUNTIME-REST-ARGUMENT-TEST",
        )
        .unwrap_or_else(|error| panic!("intern function name: {error:?}"));
    let function_word = ncl_object::symbol_function(&runtime.context, symbol)
        .unwrap_or_else(|error| panic!("function cell: {error:?}"));
    let function = FunctionObject::try_from(function_word)
        .unwrap_or_else(|error| panic!("function object: {error:?}"));
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);

    let arguments = [
        Word::fixnum(1),
        Word::fixnum(2),
        Word::fixnum(3),
        Word::fixnum(4),
        fifth.get(),
    ];
    let result = crate::support::call_macro_function(
        &mut runtime.context,
        &runtime.object,
        function,
        &arguments,
        &runtime.entry_codes,
    )
    .unwrap_or_else(|error| panic!("macro function call: {error:?}"));

    assert_eq!(
        ncl_object::car(&runtime.context, result),
        Ok(Word::fixnum(42))
    );
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "BuiltinImplementation::direct requires the Result callback signature"
)]
fn stale_macro_target(
    _ctx: &mut ncl_object::ThreadContext,
    _runtime: &ncl_object::Runtime,
    _args: &ncl_object::BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ncl_object::ObjectError> {
    Ok(Word::NIL)
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn native_call_reports_pending_non_local_exit_after_preserving_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    #[cfg(target_arch = "x86_64")]
    let machine_code = [
        0xb8, 0x54, 0, 0, 0, // mov eax, (42 << 1)
        0xba, 1, 0, 0, 0,    // mov edx, 1
        0xc3, // ret
    ];
    #[cfg(target_arch = "aarch64")]
    let machine_code = [
        0x80, 0x0a, 0x80, 0xd2, // mov x0, #84
        0x21, 0x00, 0x80, 0xd2, // mov x1, #1
        0xc0, 0x03, 0x5f, 0xd6, // ret
    ];
    let mut native = ncl_sys::alloc_code(machine_code.len()).unwrap();
    ncl_sys::write_code(&mut native, 0, &machine_code).unwrap();
    ncl_sys::publish_code(&mut native).unwrap();
    let code = make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        machine_code.len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("code object: {error:?}"));
    let closure = make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )
    .unwrap_or_else(|error| panic!("closure: {error:?}"));
    let function = ncl_object::FunctionObject::try_from(closure.as_word())
        .unwrap_or_else(|error| panic!("function object: {error:?}"));
    let mut caller = RuntimeFunctionCaller;
    let mut values = MultipleValues::new();
    runtime
        .context
        .set_multiple_value_area(&[Word::fixnum(42)])
        .unwrap_or_else(|error| panic!("multiple value area: {error:?}"));
    runtime.context.set_non_local_exit(true);

    assert_eq!(
        caller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[]),
            &mut values,
        ),
        Err(ncl_object::ObjectError::NonLocalExit)
    );
    assert_eq!(values.as_slice(), &[Word::fixnum(42)]);
    assert!(runtime.context.take_non_local_exit());
}
