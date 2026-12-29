//! Malformed method registries are rejected during initialization checks.

use ncl_object::{
    BuiltinArgs, FunctionObject, Handle, Local, MultipleValues, ObjectError, Runtime, Scope,
    ThreadContext, Word,
};

fn list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    elements: &[Handle<'ctx>],
) -> Result<Handle<'ctx>, ObjectError> {
    let words = elements
        .iter()
        .map(|element| Local::from_word(scope.get(*element).as_word()))
        .collect::<Vec<_>>();
    let words = scope.root_many(&words);
    scope.make_list(runtime, &words)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::Layout)?;
    let implementation = runtime
        .builtin_implementation(ctx, FunctionObject::try_from(function)?)
        .ok_or(ObjectError::Layout)?;
    (implementation.function)(
        ctx,
        runtime,
        &BuiltinArgs::new(args),
        &mut MultipleValues::new(),
    )
}

fn property(ctx: &ThreadContext, name: Word, key: Word) -> Result<Word, ObjectError> {
    let mut plist = ncl_object::symbol_plist(ctx, name)?;
    for _ in 0..1024 {
        if plist == Word::NIL {
            return Err(ObjectError::Layout);
        }
        let value = ncl_object::cdr(ctx, plist)?;
        if ncl_object::car(ctx, plist)? == key {
            return ncl_object::car(ctx, value);
        }
        plist = ncl_object::cdr(ctx, value)?;
    }
    Err(ObjectError::Layout)
}

fn assert_registry_unchanged<'ctx>(
    scope: &Scope<'ctx>,
    name: Handle<'ctx>,
    key: Handle<'ctx>,
    registry: Handle<'ctx>,
    expected_element: Option<Word>,
) -> Result<(), ObjectError> {
    let word = scope.get(registry).as_word();
    assert_eq!(
        property(
            scope.context(),
            scope.get(name).as_word(),
            scope.get(key).as_word()
        )?,
        word
    );
    if let Some(element) = expected_element {
        assert_eq!(ncl_object::car(scope.context(), word)?, element);
        assert_eq!(ncl_object::cdr(scope.context(), word)?, Word::NIL);
    }
    Ok(())
}

#[test]
fn initialization_checks_reject_malformed_method_registries() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let nil = Word::NIL;
    let class = ncl_clos::make_class(&mut ctx, &runtime, nil, nil, nil, nil)?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    let nil = scope.root::<Word>(Local::from_word(nil));
    let number = scope.root::<Word>(Local::from_word(Word::fixnum(5)));
    let non_list_entry = list(&mut scope, &runtime, &[number])?;
    let short_entry = list(&mut scope, &runtime, &[nil])?;
    let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
    let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;

    for (registry, expected_element) in [
        (number, None),
        (non_list_entry, Some(Word::fixnum(5))),
        (short_entry, Some(Word::NIL)),
    ] {
        let plist = list(&mut scope, &runtime, &[key, registry])?;
        let [name_word, plist_word] = [name, plist].map(|handle| scope.get(handle).as_word());
        ncl_object::set_symbol_plist(scope.context_mut(), name_word, plist_word)?;

        let arguments = scope.root_many(&[]);
        assert!(
            ncl_clos::accepted_initialization_arguments(
                &mut scope,
                &runtime,
                vec![],
                &[("ALLOCATE-INSTANCE", arguments)],
            )
            .is_err()
        );
        assert_registry_unchanged(&scope, name, key, registry, expected_element)?;
        assert!(
            ncl_clos::accepted_new_instance_arguments(&mut scope, &runtime, class, vec![]).is_err()
        );
        assert_registry_unchanged(&scope, name, key, registry, expected_element)?;
    }
    Ok(())
}

#[test]
fn generic_operations_reject_malformed_method_registries() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let nil = Word::NIL;
    let class = ncl_clos::make_class(&mut ctx, &runtime, nil, nil, nil, nil)?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    let nil = scope.root::<Word>(Local::from_word(nil));
    let number = scope.root::<Word>(Local::from_word(Word::fixnum(5)));
    let non_list_entry = list(&mut scope, &runtime, &[number])?;
    let short_entry = list(&mut scope, &runtime, &[nil])?;
    let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
    let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;
    let parameter = scope.intern(&runtime, "NCL", "REGISTRY-TEST-CLASS")?;
    let lambda_list = list(&mut scope, &runtime, &[parameter])?;
    let arguments = list(&mut scope, &runtime, &[class])?;
    let name_word = scope.get(name).as_word();
    let function = ncl_object::symbol_function(scope.context(), name_word)?;
    let function = scope.root::<Word>(Local::from_word(function));
    let key_word = scope.get(key).as_word();
    let registry = property(scope.context(), name_word, key_word)?;
    let entry = ncl_object::car(scope.context(), registry)?;
    let tail = ncl_object::cdr(scope.context(), entry)?;
    let tail = ncl_object::cdr(scope.context(), tail)?;
    let tail = ncl_object::cdr(scope.context(), tail)?;
    let method = ncl_object::car(scope.context(), tail)?;
    let method = scope.root::<Word>(Local::from_word(method));
    let original = ncl_object::symbol_plist(scope.context(), name_word)?;
    let original = scope.root::<Word>(Local::from_word(original));

    for (package, operation) in [
        ("COMMON-LISP", "%CLOS-DISPATCH"),
        ("NCL-MOP", "%ADD-METHOD-DEFAULT"),
        ("NCL-MOP", "%REMOVE-METHOD-DEFAULT"),
        ("COMMON-LISP", "%CLOS-REDEFINE-GENERIC"),
    ] {
        let function = runtime
            .function(scope.context_mut(), package, operation)
            .ok_or(ObjectError::Layout)?;
        assert!(
            runtime
                .builtin_implementation(scope.context(), FunctionObject::try_from(function)?)
                .is_some()
        );
    }

    for (registry, expected_element) in [
        (number, None),
        (non_list_entry, Some(Word::fixnum(5))),
        (short_entry, Some(Word::NIL)),
    ] {
        let tail = scope.make_cons(&runtime, registry, original)?;
        let plist = scope.make_cons(&runtime, key, tail)?;
        let [name_word, plist_word] = [name, plist].map(|handle| scope.get(handle).as_word());
        ncl_object::set_symbol_plist(scope.context_mut(), name_word, plist_word)?;
        for (package, operation, args) in [
            ("COMMON-LISP", "%CLOS-DISPATCH", [name, arguments]),
            ("NCL-MOP", "%ADD-METHOD-DEFAULT", [function, method]),
            ("NCL-MOP", "%REMOVE-METHOD-DEFAULT", [function, method]),
            ("COMMON-LISP", "%CLOS-REDEFINE-GENERIC", [name, lambda_list]),
        ] {
            let args = args.map(|arg| scope.get(arg).as_word());
            assert!(
                call(&runtime, scope.context_mut(), package, operation, &args).is_err(),
                "{operation}"
            );
            assert_registry_unchanged(&scope, name, key, registry, expected_element)?;
            let _ = scope.context_mut().take_pending_lisp_error();
        }
    }
    Ok(())
}

fn prepend_property<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: Handle<'ctx>,
    key: Handle<'ctx>,
    value: Handle<'ctx>,
) -> Result<(), ObjectError> {
    let original = ncl_object::symbol_plist(scope.context(), scope.get(name).as_word())?;
    let original = scope.root::<Word>(Local::from_word(original));
    let tail = scope.make_cons(runtime, value, original)?;
    let plist = scope.make_cons(runtime, key, tail)?;
    let [name, plist] = [name, plist].map(|handle| scope.get(handle).as_word());
    ncl_object::set_symbol_plist(scope.context_mut(), name, plist)
}

#[test]
fn allocation_rejects_a_bad_combination_order() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let class = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
    let key = scope.intern(&runtime, "NCL", "%CLOS-METHOD-COMBINATION")?;
    let plus = scope.intern(&runtime, "COMMON-LISP", "+")?;
    let bogus = scope.intern(&runtime, "KEYWORD", "BOGUS")?;
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let combination = list(&mut scope, &runtime, &[plus, bogus, nil])?;
    prepend_property(&mut scope, &runtime, name, key, combination)?;
    let class = scope.get(class).as_word();
    assert_eq!(
        call(
            &runtime,
            scope.context_mut(),
            "COMMON-LISP",
            "ALLOCATE-INSTANCE",
            &[class]
        ),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn allocation_rejects_malformed_registry_and_entry() -> Result<(), ObjectError> {
    for wrap in [false, true] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime, &mut ctx)?;
        let class = ncl_clos::make_class(
            &mut ctx,
            &runtime,
            Word::NIL,
            Word::NIL,
            Word::NIL,
            Word::NIL,
        )?;
        let mut scope = Scope::new(&mut ctx);
        let class = scope.root::<Word>(Local::from_word(class));
        let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
        let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;
        let number = scope.root::<Word>(Local::from_word(Word::fixnum(5)));
        let registry = if wrap {
            list(&mut scope, &runtime, &[number])?
        } else {
            number
        };
        prepend_property(&mut scope, &runtime, name, key, registry)?;
        let class = scope.get(class).as_word();
        assert_eq!(
            call(
                &runtime,
                scope.context_mut(),
                "COMMON-LISP",
                "ALLOCATE-INSTANCE",
                &[class]
            ),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn ensure_generic_rejects_malformed_method_lambda_lists() -> Result<(), ObjectError> {
    for malformed_entry in [false, true] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
        let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;
        let lambda_key = scope.intern(&runtime, "KEYWORD", "LAMBDA-LIST")?;
        let parameter = scope.intern(&runtime, "NCL", "X")?;
        let lambda = list(&mut scope, &runtime, &[parameter])?;
        let nil = scope.root::<Word>(Local::from_word(Word::NIL));
        let number = scope.root::<Word>(Local::from_word(Word::fixnum(5)));
        let entry = if malformed_entry {
            number
        } else {
            list(
                &mut scope,
                &runtime,
                &[nil, nil, nil, nil, nil, nil, number],
            )?
        };
        let registry = list(&mut scope, &runtime, &[entry])?;
        prepend_property(&mut scope, &runtime, name, key, registry)?;
        let args = [name, lambda_key, lambda].map(|handle| scope.get(handle).as_word());
        assert_eq!(
            call(
                &runtime,
                scope.context_mut(),
                "COMMON-LISP",
                "ENSURE-GENERIC-FUNCTION",
                &args
            ),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn initialization_rejects_method_entries_without_a_lambda_list() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let class = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
    let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let entry = list(&mut scope, &runtime, &[nil, nil, nil, nil, nil])?;
    let registry = list(&mut scope, &runtime, &[entry])?;
    prepend_property(&mut scope, &runtime, name, key, registry)?;
    let arguments = scope.root_many(&[Local::from_word(scope.get(class).as_word())]);
    assert!(matches!(
        ncl_clos::accepted_initialization_arguments(
            &mut scope,
            &runtime,
            vec![],
            &[("ALLOCATE-INSTANCE", arguments)]
        ),
        Err(ObjectError::Layout)
    ));
    assert!(matches!(
        ncl_clos::accepted_new_instance_arguments(&mut scope, &runtime, class, vec![]),
        Err(ObjectError::Layout)
    ));
    Ok(())
}
