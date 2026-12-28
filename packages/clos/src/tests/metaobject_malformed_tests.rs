//! A malformed class or type specifier is an error in the operators that read
//! it, and so is each failed allocation while a definition expands.

use super::*;

fn vector<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    words: &[Word],
) -> Result<Handle<'ctx>, ObjectError> {
    let vector = ncl_object::make_simple_vector(scope.context_mut(), runtime, words)?;
    Ok(scope.root(Local::from_word(vector)))
}

/// An instance with one unbound slot whose class has the fields `superclass`,
/// `slots`, `kind` and `effective`.
fn instance_of<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    [superclass, slots, kind, effective]: [Word; 4],
) -> Result<Handle<'ctx>, ObjectError> {
    let nil = Word::NIL;
    let class = [nil, superclass, slots, kind, effective, nil, nil, nil];
    let class = vector(scope, runtime, &class)?;
    let class = scope.get(class).as_word();
    instance_with_class(scope, runtime, class)
}

fn instance_with_class<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: Word,
) -> Result<Handle<'ctx>, ObjectError> {
    let slots = [Word::UNBOUND];
    let instance = ncl_object::make_instance(scope.context_mut(), runtime, class, &slots)?;
    Ok(scope.root(Local::from_word(instance.as_word())))
}

fn registered_instance<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    slots: Word,
) -> Result<Handle<'ctx>, ObjectError> {
    let class = make_class(scope.context_mut(), runtime, Word::NIL, Word::NIL, slots, Word::NIL)?;
    instance_with_class(scope, runtime, class)
}

fn call(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    name: &str,
    words: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    runtime.call_builtin(scope.context_mut(), function, words)
}

/// `(5 . 5)`, which is not a list.
fn dotted(scope: &mut Scope<'_>, runtime: &Runtime) -> Result<Word, ObjectError> {
    let number = scope.root(Local::from_word(NUMBER));
    let pair = scope.make_cons(runtime, number, number)?;
    Ok(scope.get(pair).as_word())
}

#[test]
fn the_slots_of_a_malformed_class_are_errors() -> Result<(), ObjectError> {
    const NAME: Word = Word::fixnum(431);
    const KEY: Word = Word::fixnum(432);
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let nil = Word::NIL;
    let structure = Word::fixnum(1);
    let pair = dotted(&mut scope, &runtime)?;
    let [plain, initialized, unlisted] = [
        vec![NAME, KEY],
        vec![NAME, KEY, NUMBER],
        vec![NAME, pair, NUMBER],
    ]
    .map(|descriptor| {
        let descriptor = vector(&mut scope, &runtime, &descriptor)?;
        let descriptor = scope.get(descriptor).as_word();
        let slots = vector(&mut scope, &runtime, &[descriptor])?;
        Ok::<_, ObjectError>(scope.get(slots).as_word())
    });
    let (plain, initialized, unlisted) = (plain?, initialized?, unlisted?);

    let complete = registered_instance(&mut scope, &runtime, plain)?;
    let complete = scope.get(complete).as_word();
    let words = [complete, Word::TRUE, KEY, NUMBER];
    assert_eq!(
        call(&mut scope, &runtime, "SHARED-INITIALIZE", &words)?,
        complete
    );
    assert_eq!(
        slot_ref(scope.context(), Instance::from_word(complete), 0)?,
        NUMBER
    );

    for (index, fields) in [
        [nil, nil, nil, NUMBER],
        [nil, unlisted, nil, unlisted],
        [nil, NUMBER, nil, plain],
        [nil, NUMBER, nil, initialized],
        [pair, plain, nil, plain],
        [pair, initialized, nil, initialized],
        [nil, unlisted, structure, unlisted],
    ]
    .into_iter()
    .enumerate()
    {
        let instance = instance_of(&mut scope, &runtime, fields)?;
        let instance = scope.get(instance).as_word();
        let class = ncl_object::instance_class(scope.context(), Instance::from_word(instance))?;
        for (name, words) in [
            ("SHARED-INITIALIZE", vec![instance, Word::TRUE]),
            ("REINITIALIZE-INSTANCE", vec![instance, KEY, NUMBER]),
            ("MAKE-INSTANCE", vec![class, KEY, NUMBER]),
        ] {
            let result = call(&mut scope, &runtime, name, &words);
            assert!(result.is_err(), "{name} for class {index}");
        }
    }
    let unclassed = instance_with_class(&mut scope, &runtime, NUMBER)?;
    let unclassed = [scope.get(unclassed).as_word(), Word::TRUE];
    assert!(call(&mut scope, &runtime, "SHARED-INITIALIZE", &unclassed).is_err());

    let class = [nil, initialized, nil, initialized];
    let instance = instance_of(&mut scope, &runtime, class)?;
    let words = [scope.get(instance).as_word(), NUMBER];
    assert!(call(&mut scope, &runtime, "SHARED-INITIALIZE", &words).is_err());
    Ok(())
}

fn third_argument(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(2)
}

/// CLHS 7.1.2: the class that MAKE-INSTANCE is given declares the
/// initialization arguments, whatever ALLOCATE-INSTANCE returns.
#[test]
fn an_instance_of_another_class_is_initialized_with_the_arguments_of_the_class()
-> Result<(), ObjectError> {
    const KEY: Word = Word::fixnum(432);
    let (runtime, mut ctx) = setup()?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("ALLOCATE-INSTANCE"),
        ),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(ARGS_1, ARGUMENT),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            third_argument,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    let mut scope = Scope::new(&mut ctx);
    let nil = Word::NIL;
    let other = registered_instance(&mut scope, &runtime, nil)?;
    let other = scope.get(other).as_word();
    let descriptor = vector(&mut scope, &runtime, &[KEY, KEY])?;
    let descriptor = scope.get(descriptor).as_word();
    let slots = vector(&mut scope, &runtime, &[descriptor])?;
    let slots = scope.get(slots).as_word();
    let model = registered_instance(&mut scope, &runtime, slots)?;
    let model = Instance::from_word(scope.get(model).as_word());
    let class = ncl_object::instance_class(scope.context(), model)?;

    let made = call(&mut scope, &runtime, "MAKE-INSTANCE", &[class, KEY, other])?;
    assert_eq!(made, other);
    let undeclared = [class, NUMBER, other];
    assert!(call(&mut scope, &runtime, "MAKE-INSTANCE", &undeclared).is_err());
    Ok(())
}

#[test]
fn unregistered_class_vector_is_rejected_without_mutation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let descriptor = vector(&mut scope, &runtime, &[Word::fixnum(431), Word::fixnum(432)])?;
    let descriptor_word = scope.get(descriptor).as_word();
    let slots = vector(&mut scope, &runtime, &[descriptor_word])?;
    let slots_word = scope.get(slots).as_word();
    let class = vector(&mut scope, &runtime, &[Word::NIL, Word::NIL, slots_word, Word::NIL, slots_word, Word::NIL, Word::NIL, Word::NIL])?;
    let class_word = scope.get(class).as_word();
    let instance = instance_with_class(&mut scope, &runtime, class_word)?;
    for name in ["SHARED-INITIALIZE", "REINITIALIZE-INSTANCE", "MAKE-INSTANCE"] {
        let class_word = scope.get(class).as_word();
        let instance_word = scope.get(instance).as_word();
        let words = match name {
            "SHARED-INITIALIZE" => vec![instance_word, Word::TRUE, Word::fixnum(432), NUMBER],
            "REINITIALIZE-INSTANCE" => vec![instance_word, Word::fixnum(432), NUMBER],
            _ => vec![class_word, Word::fixnum(432), NUMBER],
        };
        assert_eq!(call(&mut scope, &runtime, name, &words), Err(ObjectError::TypeError));
        let instance_word = scope.get(instance).as_word();
        assert_eq!(ncl_object::instance_class(scope.context(), Instance::from_word(instance_word))?, scope.get(class).as_word());
        assert!(slot_ref(scope.context(), Instance::from_word(instance_word), 0)?.is_unbound());
        for index in 0..8 {
            let expected = if matches!(index, 2 | 4) {
                scope.get(slots).as_word()
            } else {
                Word::NIL
            };
            assert_eq!(ncl_object::simple_vector_ref(scope.context(), scope.get(class).as_word(), index)?, expected);
        }
    }
    Ok(())
}

#[test]
fn registered_class_with_malformed_slots_is_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let descriptor = vector(&mut scope, &runtime, &[Word::fixnum(431), Word::fixnum(432)])?;
    let descriptor_word = scope.get(descriptor).as_word();
    let slots = vector(&mut scope, &runtime, &[descriptor_word])?;
    let slots_word = scope.get(slots).as_word();
    let instance = registered_instance(&mut scope, &runtime, slots_word)?;
    let instance_word = scope.get(instance).as_word();
    let class = ncl_object::instance_class(scope.context(), Instance::from_word(instance_word))?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(class));
    for field in [CLASS_SLOTS, CLASS_EFFECTIVE_SLOTS] {
        let class_word = scope.get(class).as_word();
        ncl_object::simple_vector_set(scope.context_mut(), class_word, field, NUMBER)?;
    }
    for name in ["SHARED-INITIALIZE", "REINITIALIZE-INSTANCE", "MAKE-INSTANCE"] {
        let class_word = scope.get(class).as_word();
        let instance_word = scope.get(instance).as_word();
        let words = match name {
            "SHARED-INITIALIZE" => vec![instance_word, Word::TRUE],
            "REINITIALIZE-INSTANCE" => vec![instance_word, Word::fixnum(432), NUMBER],
            _ => vec![class_word, Word::fixnum(432), NUMBER],
        };
        assert!(call(&mut scope, &runtime, name, &words).is_err(), "{name}");
    }
    Ok(())
}

#[test]
fn malformed_type_specifiers_and_class_graphs_are_errors() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let nil = Word::NIL;
    let values = L(&[C("VALUES")]);
    for specifier in [L(&[C("NOT"), values]), L(&[C("AND"), values])] {
        let specifier = build(&mut scope, &runtime, specifier)?;
        let specifier = scope.get(specifier).as_word();
        assert!(run(&mut scope, &runtime, typep_builtin, &[NUMBER, specifier]).is_err());
    }
    for words in [&[][..], &[NUMBER]] {
        assert!(run(&mut scope, &runtime, typep_builtin, words).is_err());
    }

    let pair = dotted(&mut scope, &runtime)?;
    let integer = build(&mut scope, &runtime, C("INTEGER"))?;
    let integer = scope.get(integer).as_word();
    for superclass in [NUMBER, pair] {
        let instance = instance_of(&mut scope, &runtime, [superclass, nil, nil, nil])?;
        let instance = scope.get(instance).as_word();
        assert!(run(&mut scope, &runtime, typep_builtin, &[instance, integer]).is_err());
    }
    Ok(())
}

#[test]
fn a_malformed_method_combination_definition_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let generic_name = build(&mut scope, &runtime, S("PROBE"))?;
    let combination_name = build(&mut scope, &runtime, S("COMBINED"))?;
    let combination_options = build(&mut scope, &runtime, L(&[]))?;
    let arguments = scope.root_many(&[]);
    for (key, definition) in [
        (METHOD_COMBINATION_FUNCTION_KEY_NAME, S("HELPER")),
        (METHOD_COMBINATION_DEFINITION_KEY_NAME, Datum::Word(NUMBER)),
        (METHOD_COMBINATION_DEFINITION_KEY_NAME, L(&[S("A"), S("B")])),
        (
            METHOD_COMBINATION_DEFINITION_KEY_NAME,
            L(&[S("A"), S("B"), S("C")]),
        ),
    ] {
        let key = build(&mut scope, &runtime, S(key))?;
        let definition = build(&mut scope, &runtime, definition)?;
        set_symbol_plist_property(&mut scope, &runtime, combination_name, key, definition)?;
        let dispatch = lib_dispatch_custom::CustomMethodCombinationDispatch {
            generic_name,
            combination_name,
            combination_options,
            arguments: &arguments,
            argument_list: combination_options,
        };
        let result = lib_dispatch_custom::dispatch_custom_method_combination(
            &mut scope,
            &runtime,
            &dispatch,
            &mut MultipleValues::new(),
        );
        assert_eq!(result.map(|_| ()), Err(ObjectError::TypeError));
    }
    Ok(())
}

#[test]
fn definition_forms_report_each_failed_allocation() -> Result<(), ObjectError> {
    let entries: Prepare = |scope, runtime| {
        let by_value = L(&[S("X"), L(&[C("EQL"), Datum::Word(NUMBER)])]);
        let entries = [
            build(scope, runtime, by_value)?,
            build(scope, runtime, L(&[S("Y"), C("INTEGER")]))?,
        ];
        let words = entries.map(|entry| Local::from_word(scope.get(entry).as_word()));
        Ok(scope.root_many(&words))
    };
    let form: Operator = |ctx, runtime, args, _| {
        let mut scope = Scope::new(ctx);
        let list = scope.intern(runtime, COMMON_LISP, "LIST")?;
        let entries = root_words(&mut scope, args.as_slice());
        let form = specializers_form(&mut scope, runtime, list, &entries)?;
        Ok(scope.get(form).as_word())
    };
    let classes: Operator = |ctx, runtime, args, _| {
        let mut scope = Scope::new(ctx);
        let entries = root_words(&mut scope, args.as_slice());
        let entries = scope.make_list(runtime, &entries)?;
        let resolved = specializers_with_classes(&mut scope, runtime, entries)?;
        Ok(scope.get(resolved).as_word())
    };
    let supplied: Operator = |ctx, runtime, args, _| {
        let mut scope = Scope::new(ctx);
        let arguments = scope.root(Local::from_word(args.required(0)?));
        let form = lib_dispatch_custom::argument_optional_supplied_form(
            &mut scope, runtime, arguments, 1,
        )?;
        Ok(scope.get(form).as_word())
    };
    for operator in [form, classes, supplied] {
        assert!(sweep(entries, operator)?.is_cons());
    }

    let definition: Prepare = |scope, runtime| {
        let slot = [
            S("A"),
            K("INITARG"),
            K("A"),
            K("INITFORM"),
            Datum::Word(NUMBER),
        ];
        let form = [
            C("DEFCLASS"),
            S("PROBE"),
            L(&[C("STANDARD-OBJECT")]),
            L(&[L(&slot)]),
        ];
        let form = build(scope, runtime, L(&form))?;
        Ok(scope.root_many(&[Local::from_word(scope.get(form).as_word())]))
    };
    let define: Operator = |ctx, runtime, args, values| {
        let expansion = defclass_macro_builtin(ctx, runtime, args, values)?;
        runtime.class(ctx, "PROBE").ok_or(ObjectError::Layout)?;
        Ok(expansion)
    };
    assert!(sweep(definition, define)?.is_cons());
    Ok(())
}
