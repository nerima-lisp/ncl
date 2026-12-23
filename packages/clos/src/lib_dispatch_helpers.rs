#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MethodCombination {
    Standard,
    Plus,
    And,
    Append,
    List,
    Max,
    Min,
    Nconc,
    Or,
    Progn,
    CustomShort,
}

fn short_combination_descriptor<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let helper_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    if symbol_plist_property(scope, name, helper_key)?
        .is_some_and(|value| scope.get(value).as_word() != Word::NIL)
    {
        return Ok(None);
    }
    let key = scope.intern(runtime, "NCL", SHORT_METHOD_COMBINATION_KEY_NAME)?;
    Ok(symbol_plist_property(scope, name, key)?
        .filter(|value| scope.get(*value).as_word() != Word::NIL))
}

fn dispatch_combination_kind<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<MethodCombination, ObjectError> {
    if short_combination_descriptor(scope, runtime, name)?.is_some() {
        Ok(MethodCombination::CustomShort)
    } else {
        method_combination_kind(scope.context(), scope.get(name).as_word())
    }
}

fn method_combination_kind(
    ctx: &ThreadContext,
    name: Word,
) -> Result<MethodCombination, ObjectError> {
    if !matches!(classify_object(ctx, name), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    let symbol_name = symbol_name_string(ctx, name)?;
    let package = Package::from_word(ncl_object::symbol_package(ctx, name)?).name(ctx)?;
    let package_name = string_word_to_string(ctx, package)?;
    if package_name != COMMON_LISP {
        return Err(ObjectError::TypeError);
    }
    match symbol_name.as_str() {
        "STANDARD" => Ok(MethodCombination::Standard),
        "+" => Ok(MethodCombination::Plus),
        "AND" => Ok(MethodCombination::And),
        "APPEND" => Ok(MethodCombination::Append),
        "LIST" => Ok(MethodCombination::List),
        "MAX" => Ok(MethodCombination::Max),
        "MIN" => Ok(MethodCombination::Min),
        "NCONC" => Ok(MethodCombination::Nconc),
        "OR" => Ok(MethodCombination::Or),
        "PROGN" => Ok(MethodCombination::Progn),
        // check-added-lines: allow(wildcard) unknown built-in combination names are invalid.
        _ => Err(ObjectError::TypeError),
    }
}

type EffectiveMethod<'ctx> = ncl_object::Handle<'ctx>;

fn dispatch_list_to_handles<'ctx>(
    scope: &mut Scope<'ctx>,
    handle: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let word = scope.get(handle).as_word();
    scope.list_to_handle_vec(Local::from_word(word))
}

fn dispatch_push_handle<'ctx>(
    scope: &mut Scope<'ctx>,
    values: &mut ncl_object::HandleVec<'ctx>,
    handle: ncl_object::Handle<'ctx>,
) {
    let word = scope.get(handle).as_word();
    values.push(scope, Local::from_word(word));
}

fn tail_handles<'ctx>(
    scope: &mut Scope<'ctx>,
    values: &ncl_object::HandleVec<'ctx>,
) -> ncl_object::HandleVec<'ctx> {
    let words = values
        .as_slice()
        .get(1..)
        .unwrap_or(&[])
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    scope.root_many(
        &words
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    )
}

fn dispatch_method_match(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specializers: Word,
    arguments: &[Word],
) -> Result<Option<Vec<usize>>, ObjectError> {
    let specializers = form_elements(ctx, specializers)?;
    if specializers.len() > arguments.len() {
        return Ok(None);
    }
    // Finding a class allocates, so every value is read from its root again.
    ncl_object::with_rooted_slice(ctx, arguments, |ctx, arguments| {
        ncl_object::with_rooted_slice(ctx, &specializers, |ctx, specializers| {
            let mut specificity = Vec::with_capacity(specializers.len());
            for (specializer, argument) in specializers.iter().zip(arguments) {
                let fields = form_elements(ctx, specializer.get())?;
                let designator = *fields.get(1).ok_or(ObjectError::TypeError)?;
                if let Some(value) = dispatch_eql_specializer(ctx, designator)? {
                    if !ncl_lib_numbers::eql_words(ctx, argument.get(), value) {
                        return Ok(None);
                    }
                    specificity.push(usize::MAX);
                    continue;
                }
                if designator == Word::TRUE || symbol_name_string(ctx, designator)? == "T" {
                    specificity.push(0);
                    continue;
                }
                let mut expected = class_designator(ctx, runtime, designator)?;
                let rank = ncl_object::with_root(ctx, &mut expected, |ctx, expected| {
                    let actual = class_of(ctx, runtime, argument.get())?;
                    if !class_is_subclass(ctx, actual, expected.get())? {
                        return Ok(None);
                    }
                    let precedence = mop::class_precedence_order(ctx, actual)?;
                    let rank = precedence
                        .iter()
                        .position(|class| *class == expected.get())
                        .ok_or(ObjectError::Layout)?;
                    Ok(Some(precedence.len() - rank))
                })?;
                let Some(rank) = rank else {
                    return Ok(None);
                };
                specificity.push(rank);
            }
            Ok(Some(specificity))
        })
    })
}

fn dispatch_eql_specializer(
    ctx: &ThreadContext,
    designator: Word,
) -> Result<Option<Word>, ObjectError> {
    if designator.is_cons() {
        let fields = form_elements(ctx, designator)?;
        let head = *fields.first().ok_or(ObjectError::TypeError)?;
        if symbol_name_string(ctx, head)? == "EQL" {
            if fields.len() != 2 {
                return Err(ObjectError::TypeError);
            }
            return Ok(fields.get(1).copied());
        }
        return Ok(None);
    }
    if matches!(classify_object(ctx, designator), ObjectRef::SimpleVector(_))
        && simple_vector_length(ctx, designator)? == 2
        && simple_vector_ref(ctx, designator, 0)? == Word::fixnum(1)
    {
        return Ok(Some(simple_vector_ref(ctx, designator, 1)?));
    }
    Ok(None)
}

fn is_initialization_base_name<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<bool, ObjectError> {
    let name_word = scope.get(name).as_word();
    for base in [
        "INITIALIZE-INSTANCE",
        "SHARED-INITIALIZE",
        "MAKE-INSTANCE",
        "REINITIALIZE-INSTANCE",
    ] {
        let symbol = scope.intern(runtime, COMMON_LISP, base)?;
        if name_word == scope.get(symbol).as_word() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn initialization_specializers<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    is_shared_initialize: bool,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let variable = scope.intern(runtime, "NCL", "INSTANCE")?;
    let class = scope.intern(runtime, COMMON_LISP, "T")?;
    let specializer = {
        let mut values = scope.root_many(&[]);
        dispatch_push_handle(scope, &mut values, variable);
        dispatch_push_handle(scope, &mut values, class);
        scope.make_list(runtime, &values)?
    };
    let mut values = scope.root_many(&[]);
    dispatch_push_handle(scope, &mut values, specializer);
    if is_shared_initialize {
        let slot_names = scope.intern(runtime, "NCL", "SLOT-NAMES")?;
        let slot_names_specializer = {
            let mut fields = scope.root_many(&[]);
            dispatch_push_handle(scope, &mut fields, slot_names);
            dispatch_push_handle(scope, &mut fields, class);
            scope.make_list(runtime, &fields)?
        };
        dispatch_push_handle(scope, &mut values, slot_names_specializer);
    }
    scope.make_list(runtime, &values)
}
