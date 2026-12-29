use super::*;
use crate::register;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = ncl_object::FunctionObject::try_from(function)?;
    runtime.call_builtin(ctx, function, arguments)
}

/// `(%CLOS-DEFINE-CLASS 'name '(superclass...) '((slot :INITARG initarg)...))`.
fn define(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    supers: &[&str],
    slots: &[(&str, Word)],
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.intern(runtime, "NCL", name)?;
    let mut superclasses = scope.root_many(&[]);
    for superclass in supers {
        let superclass = scope.intern(runtime, "NCL", superclass)?;
        macro_push_handle(&mut scope, &mut superclasses, superclass);
    }
    let superclasses = scope.make_list(runtime, &superclasses)?;
    let key = scope.intern(runtime, "KEYWORD", "INITARG")?;
    let mut specifiers = scope.root_many(&[]);
    for (slot, initarg) in slots {
        let slot = scope.intern(runtime, "NCL", slot)?;
        let initarg = scope.root(Local::from_word(*initarg));
        let specifier = make_form(&mut scope, runtime, &[slot, key, initarg])?;
        macro_push_handle(&mut scope, &mut specifiers, specifier);
    }
    let specifiers = scope.make_list(runtime, &specifiers)?;
    let words = [name, superclasses, specifiers].map(|handle| scope.get(handle).as_word());
    define_class_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&words),
        &mut MultipleValues::new(),
    )
}

fn class(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    runtime.class(ctx, name).ok_or(ObjectError::Layout)
}

#[test]
fn a_superclass_may_be_defined_after_its_subclasses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let [first, second] = [Word::fixnum(1), Word::fixnum(2)];
    define(&mut ctx, &runtime, "LEAF", &["MIDDLE"], &[("OWN", first)])?;
    define(&mut ctx, &runtime, "MIDDLE", &["ROOT"], &[])?;
    let leaf = class(&mut ctx, &runtime, "LEAF")?;
    for name in ["MAKE-INSTANCE", "ALLOCATE-INSTANCE"] {
        assert!(call(&mut ctx, &runtime, name, &[leaf]).is_err(), "{name}");
    }
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[leaf]).is_err());
    let class_of = call(&mut ctx, &runtime, "CLASS-OF", &[leaf])?;
    assert_eq!(class_of, class(&mut ctx, &runtime, "STANDARD-CLASS")?);
    let waiting = class(&mut ctx, &runtime, "ROOT")?;
    assert_eq!(call(&mut ctx, &runtime, "CLASS-OF", &[waiting])?, class_of);

    define(&mut ctx, &runtime, "ROOT", &[], &[("INHERITED", second)])?;
    assert_eq!(class(&mut ctx, &runtime, "ROOT")?, waiting);
    assert_eq!(class(&mut ctx, &runtime, "LEAF")?, leaf);
    let value = Word::fixnum(7);
    let instance = call(
        &mut ctx,
        &runtime,
        "MAKE-INSTANCE",
        &[leaf, second, value, first, Word::TRUE],
    )?;
    let instance = ncl_object::Instance::from_word(instance);
    assert_eq!(ncl_object::slot_ref(&ctx, instance, 0), Ok(value));
    assert_eq!(ncl_object::slot_ref(&ctx, instance, 1), Ok(Word::TRUE));
    assert_eq!(ncl_object::instance_class(&ctx, instance), Ok(leaf));
    assert_eq!(class_is_subclass(&ctx, leaf, waiting), Ok(true));
    Ok(())
}

#[test]
fn an_unfinalized_class_can_be_defined_again() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(&mut ctx, &runtime, "AGAIN", &["LATER"], &[])?;
    let again = class(&mut ctx, &runtime, "AGAIN")?;
    define(
        &mut ctx,
        &runtime,
        "AGAIN",
        &["LATER"],
        &[("SLOT", Word::TRUE)],
    )?;
    assert_eq!(class(&mut ctx, &runtime, "AGAIN")?, again);
    assert_eq!(class_effective_slots(&ctx, again)?.len(), 1);
    Ok(())
}

#[test]
fn a_class_with_instances_does_not_wait_for_a_superclass() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(&mut ctx, &runtime, "USED", &[], &[])?;
    let used = class(&mut ctx, &runtime, "USED")?;
    let used = ncl_object::HeapRootedWord::new(&ctx, used)?;
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[used.get()])?;
    let instance = ncl_object::HeapRootedWord::new(&ctx, instance)?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[used.get()]).is_ok());
    define(&mut ctx, &runtime, "USED", &["LATER"], &[])?;
    assert_ne!(class(&mut ctx, &runtime, "USED")?, used.get());
    assert_eq!(class_of(&mut ctx, &runtime, instance.get()), Ok(used.get()));
    assert_eq!(mop::class_is_finalized(&ctx, used.get()), Ok(true));
    let waiting = class(&mut ctx, &runtime, "USED")?;
    let waiting = ncl_object::HeapRootedWord::new(&ctx, waiting)?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[waiting.get()]).is_err());
    let change = [instance.get(), waiting.get()];
    assert!(call(&mut ctx, &runtime, "CHANGE-CLASS", &change).is_err());
    define(&mut ctx, &runtime, "LATER", &[], &[])?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[waiting.get()]).is_ok());
    Ok(())
}

#[test]
fn instantiable_cache_tracks_class_redefinition() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(&mut ctx, &runtime, "FIRST", &[], &[])?;
    define(&mut ctx, &runtime, "SECOND", &[], &[])?;
    define(&mut ctx, &runtime, "CHILD", &["FIRST"], &[])?;
    let child = class(&mut ctx, &runtime, "CHILD")?;
    let child = ncl_object::HeapRootedWord::new(&ctx, child)?;
    call(&mut ctx, &runtime, "MAKE-INSTANCE", &[child.get()])?;
    let cache = runtime.library_word("%CLOS-INSTANTIABLE-CLASS").ok_or(ObjectError::Layout)?;
    let before = ncl_object::HeapRootedWord::new(&ctx, simple_vector_ref(&ctx, cache, 0)?)?;
    assert_eq!(simple_vector_ref(&ctx, cache, 1)?, child.get());

    define(&mut ctx, &runtime, "CHILD", &["SECOND"], &[])?;
    assert_eq!(class(&mut ctx, &runtime, "CHILD")?, child.get());
    call(&mut ctx, &runtime, "MAKE-INSTANCE", &[child.get()])?;
    let cache = runtime.library_word("%CLOS-INSTANTIABLE-CLASS").ok_or(ObjectError::Layout)?;
    assert_ne!(simple_vector_ref(&ctx, cache, 0)?, before.get());
    assert_eq!(simple_vector_ref(&ctx, cache, 1)?, child.get());
    let second = class(&mut ctx, &runtime, "SECOND")?;
    assert_eq!(class_is_subclass(&ctx, child.get(), second), Ok(true));
    Ok(())
}

#[test]
fn instantiable_cache_survives_allocation_failure_and_hits_without_allocating() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(&mut ctx, &runtime, "CACHED", &[], &[])?;
    let class_word = class(&mut ctx, &runtime, "CACHED")?;
    let previous_cache = runtime.library_word("%CLOS-INSTANTIABLE-CLASS");
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let result = {
        let mut scope = Scope::new(&mut ctx);
        let class = scope.root(Local::from_word(class_word));
        class_is_instantiable_cached(&mut scope, &runtime, class)
    };
    ctx.thread_access().set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(result, Ok(true));
    assert_eq!(runtime.library_word("%CLOS-INSTANTIABLE-CLASS"), previous_cache);
    {
        let mut scope = Scope::new(&mut ctx);
        let class = scope.root(Local::from_word(class_word));
        assert!(class_is_instantiable_cached(&mut scope, &runtime, class)?);
    }
    let class_word = class(&mut ctx, &runtime, "CACHED")?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let result = {
        let mut scope = Scope::new(&mut ctx);
        let class = scope.root(Local::from_word(class_word));
        class_is_instantiable_cached(&mut scope, &runtime, class)
    };
    let probe = ncl_object::make_simple_vector(&mut ctx, &runtime, &[]);
    ctx.thread_access().set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(result, Ok(true));
    assert_eq!(probe, Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)));
    Ok(())
}

#[test]
fn a_late_definition_must_keep_the_hierarchy_valid() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(&mut ctx, &runtime, "CHILD", &["PARENT"], &[])?;
    assert!(define(&mut ctx, &runtime, "PARENT", &["CHILD"], &[]).is_err());
    assert!(define(&mut ctx, &runtime, "SELF", &["SELF"], &[]).is_err());

    define(&mut ctx, &runtime, "A", &[], &[])?;
    define(&mut ctx, &runtime, "B", &[], &[])?;
    define(&mut ctx, &runtime, "BOTH", &["ONE", "OTHER"], &[])?;
    define(&mut ctx, &runtime, "ONE", &["A", "B"], &[])?;
    assert!(define(&mut ctx, &runtime, "OTHER", &["B", "A"], &[]).is_err());
    let both = class(&mut ctx, &runtime, "BOTH")?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[both]).is_err());
    define(&mut ctx, &runtime, "OTHER", &["B"], &[])?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[both]).is_ok());
    Ok(())
}

#[test]
fn nil_does_not_name_a_superclass() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let nil = scope.root(Local::from_word(Word::NIL));
    assert!(superclass_named(&mut scope, &runtime, nil).is_err());
    Ok(())
}

#[test]
fn a_late_definition_survives_gc_stress() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    define(
        &mut ctx,
        &runtime,
        "SUB",
        &["SUPER"],
        &[("OWN", Word::TRUE)],
    )?;
    define(
        &mut ctx,
        &runtime,
        "SUPER",
        &[],
        &[("INHERITED", Word::fixnum(1))],
    )?;
    ctx.set_gc_stress(false);
    let sub = class(&mut ctx, &runtime, "SUB")?;
    assert_eq!(class_effective_slots(&ctx, sub)?.len(), 2);
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[sub]).is_ok());
    ctx.set_gc_stress(true);
    let sub = class(&mut ctx, &runtime, "SUB")?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[sub]).is_ok());
    ctx.set_gc_stress(false);
    let sub = class(&mut ctx, &runtime, "SUB")?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let cached = {
        let mut scope = Scope::new(&mut ctx);
        let sub = scope.root(Local::from_word(sub));
        class_is_instantiable_cached(&mut scope, &runtime, sub)
    };
    let probe = ncl_object::make_simple_vector(&mut ctx, &runtime, &[]);
    ctx.thread_access().set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(cached, Ok(true));
    assert_eq!(probe, Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)));
    Ok(())
}

#[test]
fn nil_can_be_an_initarg() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    define(
        &mut ctx,
        &runtime,
        "NIL-INITARG",
        &[],
        &[("SLOT", Word::NIL)],
    )?;
    let class = class(&mut ctx, &runtime, "NIL-INITARG")?;
    let value = Word::fixnum(5);
    let instance = call(
        &mut ctx,
        &runtime,
        "MAKE-INSTANCE",
        &[class, Word::NIL, value],
    )?;
    let slot = ncl_object::slot_ref(&ctx, ncl_object::Instance::from_word(instance), 0);
    assert_eq!(slot, Ok(value));
    Ok(())
}

#[test]
fn reinitialization_checks_its_arguments() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let [known, unknown] = intern_names(
        &mut scope,
        &runtime,
        [("KEYWORD", "KNOWN"), ("KEYWORD", "UNKNOWN")],
    )?;
    let [known, unknown] = [known, unknown].map(|key| scope.get(key).as_word());
    drop(scope);
    define(&mut ctx, &runtime, "CHECKED", &[], &[("SLOT", known)])?;
    let class = class(&mut ctx, &runtime, "CHECKED")?;
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class])?;
    let value = Word::fixnum(3);
    let accepted = [instance, known, value];
    assert_eq!(
        call(&mut ctx, &runtime, "REINITIALIZE-INSTANCE", &accepted),
        Ok(instance)
    );
    let refused = [instance, unknown, value];
    assert!(call(&mut ctx, &runtime, "REINITIALIZE-INSTANCE", &refused).is_err());
    Ok(())
}

#[test]
fn predefined_classes_without_a_constructor_have_no_instances() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for name in ["INTEGER", "T", "STRUCTURE-OBJECT"] {
        let class = class(&mut ctx, &runtime, name)?;
        assert!(
            call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class]).is_err(),
            "{name}"
        );
    }
    Ok(())
}

/// Expands `(DEFCLASS name (superclass) ())`.
fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    superclass: &str,
) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let [defclass, name, superclass] = intern_names(
        &mut scope,
        runtime,
        [
            (COMMON_LISP, "DEFCLASS"),
            ("NCL", name),
            ("NCL", superclass),
        ],
    )?;
    let superclasses = make_form(&mut scope, runtime, &[superclass])?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let form = make_form(&mut scope, runtime, &[defclass, name, superclasses, nil])?;
    let form = scope.get(form).as_word();
    defclass_macro_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&[form]),
        &mut MultipleValues::new(),
    )?;
    Ok(())
}

#[test]
fn an_expansion_defines_a_class_only_below_defined_classes() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    expand(&mut ctx, &runtime, "EXPANDED", "ABSENT")?;
    assert_eq!(runtime.class(&mut ctx, "EXPANDED"), None);
    assert_eq!(runtime.class(&mut ctx, "ABSENT"), None);
    define(&mut ctx, &runtime, "ABSENT", &[], &[])?;
    expand(&mut ctx, &runtime, "EXPANDED", "ABSENT")?;
    assert!(runtime.class(&mut ctx, "EXPANDED").is_some());
    Ok(())
}

#[test]
fn a_predefined_class_is_named_by_a_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let integer = class(&mut ctx, &runtime, "INTEGER")?;
    let name = class_name_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[integer]),
        &mut MultipleValues::new(),
    )?;
    let mut scope = Scope::new(&mut ctx);
    let symbol = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    assert_eq!(scope.get(symbol).as_word(), name);
    drop(scope);
    let universal = class(&mut ctx, &runtime, "T")?;
    let name = class_name_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[universal]),
        &mut MultipleValues::new(),
    )?;
    assert_eq!(name, Word::TRUE);
    Ok(())
}

#[test]
fn a_class_name_outside_common_lisp_makes_no_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let timeout = {
        let superclass = class(&mut ctx, &runtime, "STANDARD-OBJECT")?;
        let mut scope = Scope::new(&mut ctx);
        let superclass = scope.root(Local::from_word(superclass));
        let text = "TIMEOUT".chars().collect::<Vec<_>>();
        let name = scope.make_string(&runtime, &text)?;
        let no_slots = scope.root_many(&[]);
        let slots = scope.make_simple_vector(&runtime, &no_slots)?;
        let [name, superclass, slots] =
            [name, superclass, slots].map(|handle| scope.get(handle).as_word());
        make_class(
            scope.context_mut(),
            &runtime,
            name,
            superclass,
            slots,
            Word::NIL,
        )?
    };
    let name = class_name_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[timeout]),
        &mut MultipleValues::new(),
    )?;
    assert_eq!(string_word_to_string(&ctx, name)?, "TIMEOUT");
    let package = runtime
        .find_package(&ctx, COMMON_LISP)
        .ok_or(ObjectError::Layout)?;
    let symbol = Package::from_word(package).find_symbol_by_name(&mut ctx, "TIMEOUT")?;
    assert!(symbol.is_none());
    Ok(())
}

/// Bounds a sweep, far above the allocations of one definition.
const ALLOCATION_LIMIT: usize = 8192;

/// Defines `name` below `supers` in a fresh runtime whose allocation number
/// `count` fails, after defining `earlier` below the same name.
fn define_with_a_failed_allocation(
    count: usize,
    earlier: Option<&str>,
    name: &str,
    supers: &[&str],
) -> Result<Result<Word, ObjectError>, ObjectError> {
    let (runtime, mut ctx) = setup()?;
    if let Some(subclass) = earlier {
        define(&mut ctx, &runtime, subclass, &[name], &[("OWN", Word::TRUE)])?;
    }
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = define(&mut ctx, &runtime, name, supers, &[("SLOT", Word::NIL)]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    Ok(result)
}

#[test]
fn every_failed_allocation_of_a_late_definition_is_reported() -> Result<(), ObjectError> {
    for (earlier, name, supers) in [
        (None, "SWEPT", &["ABSENT"][..]), // check-added-lines: allow(index) slice type
        (Some("WAITING"), "AWAITED", &[]),
    ] {
        let mut failures = 0;
        while let Err(error) = define_with_a_failed_allocation(failures, earlier, name, supers)? {
            let exhausted = ncl_object::StorageCondition::CapacityExceeded;
            assert_eq!(error, ObjectError::Storage(exhausted), "{name} at {failures}");
            failures += 1;
            assert!(failures < ALLOCATION_LIMIT, "{name} never succeeded");
        }
        assert!(failures > 0, "{name} allocates nothing");
    }
    Ok(())
}

#[test]
fn a_broken_superclass_list_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let root = class(&mut ctx, &runtime, "T")?;
    let improper = ncl_object::make_cons(&mut ctx, &runtime, root, Word::fixnum(1))?;
    assert!(inherits_unfinalized(&ctx, improper).is_err());
    assert!(inherits_unfinalized(&ctx, Word::fixnum(1)).is_err());
    Ok(())
}

#[test]
fn a_broken_designator_is_not_accepted_as_a_superclass() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let unnamed = ncl_object::make_symbol(&mut ctx, &runtime, Word::fixnum(1))?;
    let mut scope = Scope::new(&mut ctx);
    let unnamed = scope.root(Local::from_word(unnamed));
    assert!(reject_built_in_classes(&mut scope, &runtime, &[unnamed]).is_err());

    let broken = scope.intern(&runtime, "NCL", "BROKEN")?;
    // `1` would be read as the placeholder of a class that is not defined yet.
    runtime.define_class(scope.context_mut(), "NCL::BROKEN", Word::fixnum(5))?;
    runtime.define_class(scope.context_mut(), "BROKEN", Word::fixnum(5))?;
    assert!(reject_built_in_classes(&mut scope, &runtime, &[broken]).is_err());

    let number = scope.root(Local::from_word(Word::fixnum(1)));
    assert!(superclass_named(&mut scope, &runtime, number).is_err());
    Ok(())
}
