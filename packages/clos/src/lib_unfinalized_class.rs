/// The class that `name` names. A name without a class gets one that waits for
/// its definition, as CLHS 4.3.7 lets DEFCLASS name a superclass first. The
/// names of `NCL-MOP` are fixed, so a missing class there is an error.
fn superclass_named<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let name_word = scope.get(name).as_word();
    if let Some(class) = lookup_class_designator(scope.context_mut(), runtime, name_word)? {
        return Ok(scope.root(Local::from_word(class)));
    }
    let metaobject_package = runtime.find_package(scope.context(), NCL_MOP);
    if name_word == Word::NIL
        || metaobject_package == Some(ncl_object::symbol_package(scope.context(), name_word)?)
    {
        return Err(ObjectError::TypeError);
    }
    let class_name = symbol_name_string(scope.context(), name_word)?;
    let standard_object = scope.intern(runtime, COMMON_LISP, "STANDARD-OBJECT")?;
    let standard_object = scope.get(standard_object).as_word();
    let superclass = class_designator(scope.context_mut(), runtime, standard_object)?;
    let superclass = scope.root::<Word>(Local::from_word(superclass));
    let no_slots = scope.root_many(&[]);
    let slots = scope.make_simple_vector(runtime, &no_slots)?;
    let [name_word, superclass, slots] =
        [name, superclass, slots].map(|handle| scope.get(handle).as_word());
    let class = make_class(
        scope.context_mut(),
        runtime,
        name_word,
        superclass,
        slots,
        mop::FORWARD_REFERENCED_KIND,
    )?;
    let class = scope.root(Local::from_word(class));
    let class_word = scope.get(class).as_word();
    runtime.define_class(scope.context_mut(), class_name, class_word)?;
    advance_class_generation(scope, runtime)?;
    Ok(class)
}

/// CLHS BUILT-IN-CLASS: a built-in class can be neither redefined nor named as
/// a superclass by DEFCLASS. The same goes for STRUCTURE-OBJECT, the superclass
/// of every structure class.
///
/// # Errors
///
/// Returns a type error when one of `designators` names such a class.
fn reject_built_in_classes<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    designators: &[ncl_object::Handle<'ctx>],
) -> Result<(), ObjectError> {
    for designator in designators.iter().copied() {
        let word = scope.get(designator).as_word();
        if shadows_standard_symbol(scope.context_mut(), runtime, word)? {
            continue;
        }
        let Some(class) = lookup_class_designator(scope.context_mut(), runtime, word)? else {
            continue;
        };
        let is_built_in = !is_condition_descriptor(scope.context(), class)?
            && simple_vector_ref(scope.context(), class, CLASS_KIND)? == ClassKind::BuiltIn.word();
        if is_built_in || runtime.class(scope.context_mut(), "STRUCTURE-OBJECT") == Some(class) {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(())
}

/// Whether `designator` is a symbol other than the COMMON-LISP symbol of its
/// name. Such a symbol names no standard class, although the class table also
/// answers to the bare name.
fn shadows_standard_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
) -> Result<bool, ObjectError> {
    if designator == Word::TRUE || !matches!(classify_object(ctx, designator), ObjectRef::Symbol(_))
    {
        return Ok(false);
    }
    let name = symbol_name_string(ctx, designator)?;
    let Some(package) = runtime.find_package(ctx, COMMON_LISP) else {
        return Ok(false);
    };
    let standard = Package::from_word(package).find_symbol_by_name(ctx, &name)?;
    Ok(standard.is_some_and(|(symbol, _)| symbol != designator))
}

/// Whether every one of the superclass designators names a class already.
fn superclasses_are_defined<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    supers: &[ncl_object::Handle<'ctx>],
) -> Result<bool, ObjectError> {
    for superclass in supers.iter().copied() {
        let word = scope.get(superclass).as_word();
        if lookup_class_designator(scope.context_mut(), runtime, word)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a class of `superclass`, a direct superclass field, still waits for
/// a definition.
fn inherits_unfinalized(ctx: &ThreadContext, superclass: Word) -> Result<bool, ObjectError> {
    for parent in direct_superclasses(ctx, superclass)? {
        if !mop::class_is_finalized(ctx, parent)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Defines or redefines `class`, which has no instances because it or one of
/// its superclasses waited for a definition. Its slots, and those of the classes
/// that inherit from it, can therefore move.
///
/// # Errors
///
/// Changes nothing and returns an error when a new superclass inherits from
/// `class` or when a class loses its class precedence list.
fn define_unfinalized_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
    superclass: Word,
    slots: Word,
) -> Result<(), ObjectError> {
    for parent in direct_superclasses(ctx, superclass)? {
        if class_is_subclass(ctx, parent, class)? {
            return Err(ObjectError::TypeError);
        }
    }
    let affected = subclasses_after_superclasses(ctx, runtime, class)?;
    replace_superclass(ctx, runtime, class, superclass, &affected)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_SLOTS, slots)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_KIND, Word::NIL)?;
    let mut scope = Scope::new(ctx);
    let affected = scope.root_many::<Word>(
        &affected
            .into_iter()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    for affected_class in affected.iter().copied() {
        let class = scope.get(affected_class).as_word();
        let superclass = simple_vector_ref(scope.context(), class, CLASS_DIRECT_SUPERCLASS)?;
        let slots = simple_vector_ref(scope.context(), class, CLASS_SLOTS)?;
        let effective = merged_slots(scope.context(), superclass, slots)?;
        let effective = scope.root_many::<Word>(
            &effective
                .into_iter()
                .map(Local::from_word)
                .collect::<Vec<_>>(),
        );
        let effective = scope.make_simple_vector(runtime, &effective)?;
        let [class, effective] =
            [affected_class, effective].map(|handle| scope.get(handle).as_word());
        ncl_object::simple_vector_set(
            scope.context_mut(),
            class,
            CLASS_EFFECTIVE_SLOTS,
            effective,
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/unfinalized_class_tests.rs"]
mod unfinalized_class_tests;
