use super::*;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

#[test]
fn malformed_instantiability_cache_and_class_kind_are_not_accepted() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let class = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    assert!(class_is_instantiable_cached(&mut scope, &runtime, class)?);
    let invalid = scope.root::<Word>(Local::from_word(Word::fixnum(7)));
    assert!(class_is_instantiable_cached(&mut scope, &runtime, invalid).is_err());
    let word = scope.get(class).as_word();
    ncl_object::simple_vector_set(scope.context_mut(), word, CLASS_KIND, Word::fixnum(0))?;
    assert!(!class_is_instantiable_cached(&mut scope, &runtime, class)?);
    let word = scope.get(class).as_word();
    ncl_object::simple_vector_set(scope.context_mut(), word, CLASS_KIND, Word::NIL)?;
    runtime.register_library_word("%CLOS-INSTANTIABLE-CLASS", Word::fixnum(3));
    assert!(class_is_instantiable_cached(&mut scope, &runtime, class).is_err());
    Ok(())
}

#[test]
fn truncated_cache_and_generation_cells_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let class = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root::<Word>(Local::from_word(class));
    let cell = class_generation_cell(&mut scope, &runtime)?;
    let generation = car(scope.context(), scope.get(cell).as_word())?;
    let generation = scope.root::<Word>(Local::from_word(generation));
    for length in 0..=2 {
        let mut fields = scope.root_many(&[]);
        if length > 0 {
            dispatch_push_handle(&mut scope, &mut fields, generation);
        }
        if length > 1 {
            dispatch_push_handle(&mut scope, &mut fields, class);
        }
        let cache = scope.make_simple_vector(&runtime, &fields)?;
        runtime.register_library_word("%CLOS-INSTANTIABLE-CLASS", scope.get(cache).as_word());
        assert!(class_is_instantiable_cached(&mut scope, &runtime, class).is_err());
    }
    runtime.register_library_word("%CLOS-CLASS-GENERATION", Word::fixnum(3));
    assert!(class_is_instantiable_cached(&mut scope, &runtime, class).is_err());
    Ok(())
}

#[test]
fn structure_allocation_rejects_unregistered_class_descriptors() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let class = make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::fixnum(1),
    )?;
    assert!(allocate_structure(&mut ctx, &runtime, class).is_err());
    let class = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    assert!(allocate_structure(&mut ctx, &runtime, class).is_err());
    assert!(allocate_structure(&mut ctx, &runtime, Word::fixnum(7)).is_err());
    Ok(())
}

#[test]
fn malformed_allocatable_class_registry_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let class = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    runtime.register_library_word(ALLOCATABLE_CLASSES, Word::fixnum(7));
    assert!(allocatable_classes(&ctx, &runtime, Word::NIL).is_err());
    assert!(
        allocate_instance_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[class]),
            &mut MultipleValues::new(),
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn allocation_rejects_missing_classes_and_invalid_generation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    assert!(
        allocate_instance_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[]),
            &mut MultipleValues::new(),
        )
        .is_err()
    );
    assert!(
        allocate_instance_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[Word::fixnum(7)]),
            &mut MultipleValues::new(),
        )
        .is_err()
    );
    runtime.register_library_word("%CLOS-CLASS-GENERATION", Word::fixnum(7));
    assert!(
        allocate_instance_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[Word::fixnum(7)]),
            &mut MultipleValues::new(),
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn invalid_dispatch_selections_and_missing_registry_fail_closed() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "%NO-METHOD-REGISTRY")?;
    let arguments = scope.root_many(&[]);
    let mut values = MultipleValues::new();
    assert_eq!(
        dispatch_uncached_initialization(
            &mut scope,
            &runtime,
            name,
            &arguments,
            "%NONE",
            &mut values
        )?,
        None
    );
    for selected in [
        SelectedCall::Method {
            function: Word::fixnum(7),
            next: Word::NIL,
            builtin: true,
        },
        SelectedCall::Method {
            function: Word::fixnum(7),
            next: Word::NIL,
            builtin: false,
        },
        SelectedCall::Core(Word::fixnum(7)),
    ] {
        assert!(
            invoke_initialization_selection(
                &mut scope,
                &runtime,
                selected,
                &arguments,
                "%NONE",
                &mut values
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn uncached_initialization_declines_missing_and_custom_methods() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = super::dispatch_cache_tests::setup()?;
    let mut scope = Scope::new(&mut ctx);
    let integer = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    let name = super::dispatch_cache_tests::define(
        &mut scope,
        &runtime,
        &["X"],
        &[(integer, "CLASS-OF")],
    )?;
    let arguments = root_words(&mut scope, &[Word::NIL]);
    let mut values = MultipleValues::new();
    assert_eq!(
        dispatch_uncached_initialization(
            &mut scope,
            &runtime,
            name,
            &arguments,
            "%NONE",
            &mut values
        )?,
        None
    );
    let (combination, _, _) = generic_method_combination(&mut scope, &runtime, name)?;
    let key = scope.intern(&runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    let custom = scope.root::<Word>(Local::from_word(Word::TRUE));
    set_symbol_plist_property(&mut scope, &runtime, combination, key, custom)?;
    assert_eq!(
        dispatch_uncached_initialization(
            &mut scope,
            &runtime,
            name,
            &arguments,
            "%NONE",
            &mut values
        )?,
        None
    );
    Ok(())
}

#[test]
fn malformed_lambda_lists_and_keyword_parameters_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let number = scope.root::<Word>(Local::from_word(Word::fixnum(7)));
    assert!(lambda_shape(&mut scope, &runtime, number).is_err());
    assert!(parameter_keyword(&mut scope, &runtime, number).is_err());
    let key = scope.intern(&runtime, "KEYWORD", "BOUNDARY-KEY")?;
    let variable = scope.intern(&runtime, "NCL", "BOUNDARY-VARIABLE")?;
    let pair = make_form(&mut scope, &runtime, &[key, variable])?;
    let parameter = make_form(&mut scope, &runtime, &[pair])?;
    let actual = parameter_keyword(&mut scope, &runtime, parameter)?;
    assert_eq!(scope.get(actual).as_word(), scope.get(key).as_word());
    let generic = make_form(&mut scope, &runtime, &[variable])?;
    assert_eq!(
        require_congruent(&mut scope, &runtime, generic, number),
        Err(ObjectError::TypeError)
    );
    let empty = scope.root::<Word>(Local::from_word(Word::NIL));
    assert_eq!(
        require_congruent(&mut scope, &runtime, generic, empty),
        Err(ObjectError::Layout)
    );
    let entry = make_form(
        &mut scope,
        &runtime,
        &[empty, empty, empty, empty, empty, empty, number],
    )?;
    assert!(require_congruent(&mut scope, &runtime, generic, entry).is_err());
    Ok(())
}
