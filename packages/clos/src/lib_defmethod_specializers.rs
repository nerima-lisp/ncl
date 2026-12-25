/// Builds the form that yields a method's registry specializer list. The form of an
/// `(eql form)` specializer is evaluated once, when the method definition is evaluated.
fn specializers_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    list: ncl_object::Handle<'ctx>,
    specializers: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [eql] = intern_names(scope, runtime, [(COMMON_LISP, "EQL")])?;
    let quoted_eql = quoted(scope, runtime, eql)?;
    let mut entries = scope.root_many(&[]);
    macro_push_handle(scope, &mut entries, list);
    for field in specializers.iter().copied() {
        let parts = macro_list_to_handles(scope, field)?;
        let value_form = match parts.as_slice() {
            [_, designator, ..] if scope.get(*designator).as_word().is_cons() => {
                dispatch_eql_specializer(scope.context(), scope.get(*designator).as_word())?
            }
            [] | [_] | [_, _, ..] => None,
        };
        let entry = match (parts.as_slice().first().copied(), value_form) {
            (Some(parameter), Some(value_form)) => {
                let value_form = scope.root(ncl_object::Local::from_word(value_form));
                let eql_form = make_form(scope, runtime, &[list, quoted_eql, value_form])?;
                let parameter = quoted(scope, runtime, parameter)?;
                make_form(scope, runtime, &[list, parameter, eql_form])?
            }
            (None, _) | (Some(_), None) => quoted(scope, runtime, field)?,
        };
        macro_push_handle(scope, &mut entries, entry);
    }
    scope.make_list(runtime, &entries)
}

/// Adds to each `(parameter name)` entry the class that `name` has now, so that
/// the method keeps its class when `(SETF FIND-CLASS)` removes the name.
fn specializers_with_classes<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    specializers: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let entries = macro_list_to_handles(scope, specializers)?;
    let mut resolved = scope.root_many(&[]);
    for entry in entries.iter().copied() {
        let mut fields = macro_list_to_handles(scope, entry)?;
        let class = match fields.as_slice() {
            [_, name] if is_class_name(scope, *name) => {
                let name = scope.get(*name).as_word();
                lookup_class_designator(scope.context_mut(), runtime, name)?
            }
            [] | [_] | [_, _] | [_, _, _, ..] => None,
        };
        let Some(class) = class else {
            macro_push_handle(scope, &mut resolved, entry);
            continue;
        };
        fields.push(scope, ncl_object::Local::from_word(class));
        let entry = scope.make_list(runtime, &fields)?;
        macro_push_handle(scope, &mut resolved, entry);
    }
    scope.make_list(runtime, &resolved)
}

fn is_class_name<'ctx>(
    scope: &ncl_object::Scope<'ctx>,
    designator: ncl_object::Handle<'ctx>,
) -> bool {
    matches!(
        classify_object(scope.context(), scope.get(designator).as_word()),
        ObjectRef::Symbol(_)
    )
}

/// The class designator of a registry entry `(parameter designator [class])`:
/// the recorded class once the designator no longer names one.
fn specializer_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    entry: Word,
) -> Result<Word, ObjectError> {
    let fields = form_elements(ctx, entry)?;
    let designator = *fields.get(1).ok_or(ObjectError::TypeError)?;
    let Some(class) = fields.get(2).copied() else {
        return Ok(designator);
    };
    Ok(if lookup_class_designator(ctx, runtime, designator)?.is_some() {
        designator
    } else {
        class
    })
}

/// Whether `designator` is the class T, by name or as an object.
fn is_universal_designator(ctx: &ThreadContext, designator: Word) -> Result<bool, ObjectError> {
    if designator == Word::TRUE {
        return Ok(true);
    }
    match classify_object(ctx, designator) {
        // A class object is compared with the class of the argument instead.
        ObjectRef::SimpleVector(_) => Ok(false),
        // check-added-lines: allow(wildcard) every other designator must be a name
        _ => Ok(symbol_name_string(ctx, designator)? == "T"),
    }
}
