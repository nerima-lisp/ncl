use super::*;
use crate::register;

type Callback = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;

pub fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    make_current_package(&mut ctx, &runtime, "NCL")?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("%ARGUMENT-COUNT"),
        ),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(ARGS_1, ARGUMENT),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            argument_count,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    Ok((runtime, ctx))
}

fn argument_count(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    i64::try_from(args.as_slice().len())
        .map(Word::fixnum)
        .map_err(|_| ObjectError::Layout)
}

#[test]
fn generic_name_search_stops_at_the_matching_entry() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let symbol = scope.intern(&runtime, "NCL", GENERIC_FUNCTION_MAP_SYMBOL)?;
    let key = scope.intern(&runtime, "NCL", GENERIC_FUNCTION_MAP_KEY)?;
    let mut entries = Vec::new();
    for value in 0..3 {
        let function = scope.root(Local::from_word(Word::fixnum(value)));
        let name = scope.root(Local::from_word(Word::fixnum(value + 10)));
        entries.push(make_form(&mut scope, &runtime, &[function, name])?);
    }
    let mut tail = scope.root(Local::from_word(Word::fixnum(99)));
    for entry in entries.iter().rev().copied() {
        tail = scope.make_cons(&runtime, entry, tail)?;
    }
    set_symbol_plist_property(&mut scope, &runtime, symbol, key, tail)?;
    for value in 0..3 {
        let function = scope.root(Local::from_word(Word::fixnum(value)));
        let name =
            generic_function_name(&mut scope, &runtime, function)?.ok_or(ObjectError::Layout)?;
        assert_eq!(scope.get(name).as_word(), Word::fixnum(value + 10));
    }
    let absent = scope.root(Local::from_word(Word::fixnum(42)));
    assert!(matches!(
        generic_function_name(&mut scope, &runtime, absent),
        Err(ObjectError::TypeError)
    ));
    let proper = make_form(&mut scope, &runtime, &entries)?;
    set_symbol_plist_property(&mut scope, &runtime, symbol, key, proper)?;
    assert!(generic_function_name(&mut scope, &runtime, absent)?.is_none());
    Ok(())
}

#[test]
fn initialization_cache_and_normal_dispatch_make_equivalent_instances() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let parent = runtime
        .class(scope.context_mut(), "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let key = Word::fixnum(501);
    let class = super::class_memo_tests::class_with_slot(&mut scope, &runtime, parent, key)?;
    let name = scope.intern(&runtime, COMMON_LISP, "MAKE-INSTANCE")?;
    let name_word = scope.get(name).as_word();
    assert!(current_dispatch_cache(scope.context_mut(), name_word)?.is_none());
    scope.context_mut().set_strict_forwarding(true);
    for value in [11, 29, 47] {
        scope.context_mut().set_gc_stress(true);
        let words = [scope.get(class).as_word(), key, Word::fixnum(value)];
        let object = dispatch_cached_initialization(
            scope.context_mut(),
            &runtime,
            "MAKE-INSTANCE",
            "%MAKE-INSTANCE-DEFAULT",
            &BuiltinArgs::new(&words),
            &mut MultipleValues::new(),
        )?;
        if value == 11 {
            let name_word = scope.get(name).as_word();
            assert!(current_dispatch_cache(scope.context_mut(), name_word)?.is_some());
        }
        let object: Handle<'_, Word> = scope.root(Local::from_word(object));
        let actual = instance_class(
            scope.context(),
            Instance::from_word(scope.get(object).as_word()),
        )?;
        assert_eq!(actual, scope.get(class).as_word());
        assert_eq!(
            ncl_object::slot_ref(
                scope.context(),
                Instance::from_word(scope.get(object).as_word()),
                0
            )?,
            Word::fixnum(value)
        );
        let words = [scope.get(class).as_word(), key, Word::fixnum(value)];
        let object = lib_method_combination_registration::dispatch_generic_function(
            scope.context_mut(),
            &runtime,
            (COMMON_LISP, "MAKE-INSTANCE"),
            &words,
            &mut MultipleValues::new(),
        )?;
        let object: Handle<'_, Word> = scope.root(Local::from_word(object));
        let instance = Instance::from_word(scope.get(object).as_word());
        assert_eq!(
            instance_class(scope.context(), instance)?,
            scope.get(class).as_word()
        );
        assert_eq!(
            ncl_object::slot_ref(scope.context(), instance, 0)?,
            Word::fixnum(value)
        );
        scope.context_mut().set_gc_stress(false);
    }
    let name_word = scope.get(name).as_word();
    assert!(current_dispatch_cache(scope.context_mut(), name_word)?.is_some());
    Ok(())
}

#[test]
fn initialization_lookup_resolves_a_second_specialized_argument() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let parent = runtime
        .class(scope.context_mut(), "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let class =
        super::class_memo_tests::class_with_slot(&mut scope, &runtime, parent, Word::fixnum(501))?;
    let name = scope.intern(&runtime, COMMON_LISP, "MAKE-INSTANCE")?;
    let x = scope.intern(&runtime, "NCL", "X")?;
    let y = scope.intern(&runtime, "NCL", "Y")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let nine = scope.root(Local::from_word(Word::fixnum(9)));
    let exact = make_form(&mut scope, &runtime, &[eql, nine])?;
    let first = make_form(&mut scope, &runtime, &[x, top])?;
    let second = make_form(&mut scope, &runtime, &[y, exact])?;
    let specializers = make_form(&mut scope, &runtime, &[first, second])?;
    let function = scope.intern(&runtime, COMMON_LISP, "%ARGUMENT-COUNT")?;
    let function = symbol_function(scope.context(), scope.get(function).as_word())?;
    let function = scope.root(Local::from_word(function));
    let nil = scope.root(Local::from_word(Word::NIL));
    let entry = make_form(
        &mut scope,
        &runtime,
        &[specializers, nil, function, nil, nil, nil, nil],
    )?;
    let registry = make_form(&mut scope, &runtime, &[entry])?;
    set_method_registry(&mut scope, &runtime, name, registry)?;
    let words = [scope.get(class).as_word(), Word::fixnum(9)];
    assert_eq!(
        dispatch_cached_initialization(
            scope.context_mut(),
            &runtime,
            "MAKE-INSTANCE",
            "%MAKE-INSTANCE-DEFAULT",
            &BuiltinArgs::new(&words),
            &mut MultipleValues::new(),
        )?,
        Word::fixnum(2)
    );
    let words = [scope.get(class).as_word(), Word::fixnum(9)];
    let arguments = root_words(&mut scope, &words);
    let selected = cached_initialization_call(&mut scope, &runtime, name, &arguments, true)?;
    assert!(
        matches!(selected, Some(SelectedCall::Method { function: found, .. }) if found == scope.get(function).as_word())
    );
    Ok(())
}

#[test]
fn make_instance_caches_class_and_symbol_designators() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let parent = runtime
        .class(scope.context_mut(), "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let class =
        super::class_memo_tests::class_with_slot(&mut scope, &runtime, parent, Word::fixnum(501))?;
    let class_word = scope.get(class).as_word();
    runtime.define_class(scope.context_mut(), "NCL-CACHED-INSTANCE", class_word)?;
    let symbol = scope.intern(&runtime, "NCL", "NCL-CACHED-INSTANCE")?;
    let generic = scope.intern(&runtime, COMMON_LISP, "MAKE-INSTANCE")?;
    for designator in [class, symbol] {
        for _ in 0..2 {
            let words = [scope.get(designator).as_word()];
            dispatch_cached_initialization(
                scope.context_mut(),
                &runtime,
                "MAKE-INSTANCE",
                "%MAKE-INSTANCE-DEFAULT",
                &BuiltinArgs::new(&words),
                &mut MultipleValues::new(),
            )?;
            let words = [scope.get(designator).as_word()];
            let arguments = root_words(&mut scope, &words);
            assert!(
                cached_initialization_call(&mut scope, &runtime, generic, &arguments, true)?
                    .is_some()
            );
        }
    }
    Ok(())
}

#[test]
fn failed_class_preparation_keeps_the_missing_cache_result() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let bad_name = scope.intern(&runtime, "NCL", "BROKEN-CLASS-NAME")?;
    let bad_name_word = scope.get(bad_name).as_word();
    scope.context_mut().write_object_slot(
        bad_name_word,
        ncl_object::symbol_offset::NAME,
        Word::fixnum(9),
    )?;
    let bad_name_word = scope.get(bad_name).as_word();
    let fields = root_words(&mut scope, &[bad_name_word, Word::NIL, Word::NIL]);
    let malformed = scope.make_simple_vector(&runtime, &fields)?;
    let malformed_word = scope.get(malformed).as_word();
    assert!(class_of(scope.context_mut(), &runtime, malformed_word).is_err());
    let malformed_word = scope.get(malformed).as_word();
    let arguments = root_words(&mut scope, &[malformed_word]);
    let name = scope.intern(&runtime, "NCL", "NO-CACHE-HERE")?;
    assert!(cached_initialization_call(&mut scope, &runtime, name, &arguments, true)?.is_none());
    Ok(())
}

fn run(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    builtin: Callback,
    words: &[Word],
) -> Result<Word, ObjectError> {
    builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(words),
        &mut MultipleValues::new(),
    )
}

/// `define_qualified` for methods without a qualifier.
pub fn define<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: &[&str],
    methods: &[(ncl_object::Handle<'ctx>, &str)],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let methods = methods
        .iter()
        .map(|(specializer, function)| (None, *specializer, *function))
        .collect::<Vec<_>>();
    define_qualified(scope, runtime, lambda_list, &methods)
}

/// Gives the generic function `name` the lambda list `lambda_list` and one
/// method for each `(qualifier, specializer, function)`: the first method calls
/// the first function name, and so on.
pub fn define_qualified<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: &[&str],
    methods: &[(Option<&str>, ncl_object::Handle<'ctx>, &str)],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let name = scope.intern(runtime, "NCL", "CACHED")?;
    let mut parameters = scope.root_many(&[]);
    for parameter in lambda_list {
        let package = if parameter.starts_with('&') {
            COMMON_LISP
        } else {
            "NCL"
        };
        let parameter = scope.intern(runtime, package, parameter)?;
        dispatch_push_handle(scope, &mut parameters, parameter);
    }
    let parameters = scope.make_list(runtime, &parameters)?;
    set_generic_lambda_list(scope, runtime, name, parameters)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let variable = scope.intern(runtime, "NCL", "X")?;
    let mut entries = scope.root_many(&[]);
    for (qualifier, specializer, function) in methods.iter().copied() {
        let (qualifier, qualifiers) = match qualifier {
            Some(qualifier) => {
                let package = if qualifier == "AND" {
                    COMMON_LISP
                } else {
                    "KEYWORD"
                };
                let qualifier = scope.intern(runtime, package, qualifier)?;
                (qualifier, make_form(scope, runtime, &[qualifier])?)
            }
            None => (nil, nil),
        };
        let specializer = make_form(scope, runtime, &[variable, specializer])?;
        let specializers = make_form(scope, runtime, &[specializer])?;
        let function = scope.intern(runtime, COMMON_LISP, function)?;
        let function = symbol_function(scope.context(), scope.get(function).as_word())?;
        let function = scope.root(Local::from_word(function));
        let entry = make_form(
            scope,
            runtime,
            &[
                specializers,
                qualifier,
                function,
                nil,
                qualifiers,
                nil,
                parameters,
            ],
        )?;
        dispatch_push_handle(scope, &mut entries, entry);
    }
    let registry = scope.make_list(runtime, &entries)?;
    set_method_registry(scope, runtime, name, registry)?;
    Ok(name)
}

pub fn call<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let arguments = scope.root_many(
        &arguments
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let arguments = scope.make_list(runtime, &arguments)?;
    let words = [name, arguments].map(|handle| scope.get(handle).as_word());
    run(scope, runtime, clos_dispatch_builtin, &words)
}

pub fn stored_entries<'ctx>(
    scope: &mut Scope<'ctx>,
    _runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Option<usize>, ObjectError> {
    let name = scope.get(name).as_word();
    let cache = current_dispatch_cache(scope.context_mut(), name)?;
    Ok(cache.map(|(_, cache)| cache.entries_length / cache.entry_width()))
}

pub fn class_named(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let name = scope.intern(runtime, COMMON_LISP, name)?;
    let name = scope.get(name).as_word();
    class_designator(scope.context_mut(), runtime, name)
}

#[test]
fn a_repeated_call_uses_the_stored_methods_until_the_methods_change() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let integer = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let methods = [(integer, "CLASS-OF"), (top, "%CLOS-NEXT-METHOD-P")];
    let name = define(&mut scope, &runtime, &["X"], &methods)?;
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    for argument in [7, 8] {
        let result = call(&mut scope, &runtime, name, &[Word::fixnum(argument)])?;
        assert_eq!(result, integer_class);
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    }
    assert_eq!(call(&mut scope, &runtime, name, &[Word::NIL])?, Word::NIL);
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(2));

    let name = define(&mut scope, &runtime, &["X"], &methods[1..])?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    let result = call(&mut scope, &runtime, name, &[Word::fixnum(7)])?;
    assert_eq!(result, Word::TRUE);
    Ok(())
}

#[test]
fn an_eql_specializer_separates_arguments_of_one_class() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let integer = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    let mut methods = vec![(integer, "CLASS-OF")];
    for value in 0..20 {
        let value = scope.root(Local::from_word(Word::fixnum(value)));
        let specializer = make_form(&mut scope, &runtime, &[eql, value])?;
        methods.push((specializer, "%CLOS-NEXT-METHOD-P"));
    }
    let name = define(&mut scope, &runtime, &["X"], &methods)?;
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    for _ in 0..2 {
        for argument in [0, 1] {
            let result = call(&mut scope, &runtime, name, &[Word::fixnum(argument)])?;
            assert_eq!(result, Word::TRUE);
        }
        for argument in [20, 21] {
            let result = call(&mut scope, &runtime, name, &[Word::fixnum(argument)])?;
            assert_eq!(result, integer_class);
        }
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(3));
    }
    for argument in 2..20 {
        call(&mut scope, &runtime, name, &[Word::fixnum(argument)])?;
        let stored = stored_entries(&mut scope, &runtime, name)?;
        assert!(stored.is_some_and(|stored| stored <= DISPATCH_CACHE_LIMIT));
    }
    Ok(())
}

#[test]
fn a_class_name_that_moves_invalidates_the_stored_methods() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let alias = scope.intern(&runtime, "NCL", "CACHED-ALIAS")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    for (class, expected) in [("INTEGER", None), ("SYMBOL", Some(Word::TRUE))] {
        let class = class_named(&mut scope, &runtime, class)?;
        let words = [scope.get(alias).as_word(), class];
        run(&mut scope, &runtime, set_find_class_builtin, &words)?;
        let key = scope.intern(&runtime, "NCL", "CACHED")?;
        if expected.is_none() {
            let methods = [(alias, "CLASS-OF"), (top, "%CLOS-NEXT-METHOD-P")];
            define(&mut scope, &runtime, &["X"], &methods)?;
        }
        let result = call(&mut scope, &runtime, key, &[Word::fixnum(7)])?;
        let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
        assert_eq!(result, expected.unwrap_or(integer_class));
        assert_eq!(stored_entries(&mut scope, &runtime, key)?, Some(1));
    }
    Ok(())
}

#[test]
fn a_stored_call_still_checks_its_arguments() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let methods = [(top, "%ARGUMENT-COUNT")];
    let size = scope.intern(&runtime, "KEYWORD", "SIZE")?;
    let other = scope.intern(&runtime, "KEYWORD", "OTHER")?;
    let [size, other] = [size, other].map(|key| scope.get(key).as_word());
    let one = Word::fixnum(1);
    let cases: [(&[&str], &[Word], &[Word]); 3] = [
        (&["X"], &[one], &[one, one]),
        (
            &["X", "&KEY", "SIZE"],
            &[one, size, one],
            &[one, other, one],
        ),
        (&["X", "&KEY", "SIZE"], &[one], &[one, size]),
    ];
    for (lambda_list, accepted, rejected) in cases {
        let name = define(&mut scope, &runtime, lambda_list, &methods)?;
        for _ in 0..2 {
            call(&mut scope, &runtime, name, accepted)?;
            assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
            assert!(call(&mut scope, &runtime, name, rejected).is_err());
            assert!(scope.context_mut().take_pending_lisp_error().is_some());
        }
        assert!(call(&mut scope, &runtime, name, &[]).is_err());
        assert!(scope.context_mut().take_pending_lisp_error().is_some());
    }
    Ok(())
}

#[test]
fn a_repeated_call_accepts_what_the_first_one_accepted() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let other = scope.intern(&runtime, "KEYWORD", "OTHER")?;
    let allow = scope.intern(&runtime, "KEYWORD", "ALLOW-OTHER-KEYS")?;
    let [other, allow] = [other, allow].map(|key| scope.get(key).as_word());
    let one = Word::fixnum(1);
    let cases: [(&[&str], &[Word]); 4] = [
        (&["X", "&REST", "MORE"], &[one, one]),
        (&["X", "&KEY", "&ALLOW-OTHER-KEYS"], &[one, other, one]),
        (&["X", "&OPTIONAL", "Y"], &[one, one]),
        (&["X", "&KEY"], &[one, other, one, allow, one]),
    ];
    for (lambda_list, arguments) in cases {
        let name = define(
            &mut scope,
            &runtime,
            lambda_list,
            &[(top, "%ARGUMENT-COUNT")],
        )?;
        for _ in 0..2 {
            let result = call(&mut scope, &runtime, name, arguments)?;
            let supplied = i64::try_from(arguments.len()).map_err(|_| ObjectError::Layout)?;
            assert_eq!(result, Word::fixnum(supplied));
        }
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    }
    Ok(())
}

#[test]
fn a_repeated_call_keeps_the_qualified_methods() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    let cases = [
        ("AROUND", integer_class),
        ("BEFORE", Word::TRUE),
        ("AFTER", Word::TRUE),
    ];
    for (qualifier, expected) in cases {
        let mut methods = [
            (Some(qualifier), top, "CLASS-OF"),
            (None, top, "%CLOS-NEXT-METHOD-P"),
        ];
        // The qualifier decides the result, not the order of the methods.
        for _ in 0..2 {
            let name = define_qualified(&mut scope, &runtime, &["X"], &methods)?;
            for _ in 0..2 {
                let result = call(&mut scope, &runtime, name, &[Word::fixnum(7)])?;
                assert_eq!(result, expected, "{qualifier}");
                assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
            }
            methods.reverse();
        }
    }
    Ok(())
}

#[test]
fn methods_selected_before_a_change_are_not_used_after_it() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let methods = [(top, "%CLOS-NEXT-METHOD-P")];
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    let selected = scope.intern(&runtime, COMMON_LISP, "CLASS-OF")?;
    let selected = symbol_function(scope.context(), scope.get(selected).as_word())?;
    let selected = scope.root(Local::from_word(selected));
    for change in ["NOTHING", "METHODS", "CLASSES"] {
        let name = define(&mut scope, &runtime, &["X"], &methods)?;
        let state = dispatch_state(&mut scope, &runtime, name)?;
        let registry = method_registry(&mut scope, &runtime, name)?;
        let entries = dispatch_list_to_handles(&mut scope, registry)?;
        let arguments = root_words(&mut scope, &[Word::fixnum(7)]);
        let continuation = make_form(&mut scope, &runtime, &[selected, name])?;
        match change {
            "METHODS" => {
                define(&mut scope, &runtime, &["X"], &methods)?;
            }
            "CLASSES" => advance_class_generation(&mut scope, &runtime)?,
            _ => {}
        }
        cache_continuation(
            &mut scope,
            &runtime,
            name,
            &arguments,
            &entries,
            &state,
            continuation,
        )?;
        let expected = if change == "NOTHING" {
            integer_class
        } else {
            Word::TRUE
        };
        let result = call(&mut scope, &runtime, name, &[Word::fixnum(7)])?;
        assert_eq!(result, expected);
    }
    Ok(())
}
