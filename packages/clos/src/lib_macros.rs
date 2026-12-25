const GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME: &str = "%CLOS-GENERIC-FUNCTION-LAMBDA-LIST";
const MACRO_FORM: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("FORM"),
    ty: ncl_object::ParameterType::Any,
};
const MACRO_ENV: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ENV"),
    ty: ncl_object::ParameterType::Any,
};

fn defgeneric_method_combination<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let method_combination_keyword = scope.intern(runtime, "KEYWORD", "METHOD-COMBINATION")?;
    let most_specific_first = scope.intern(runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let most_specific_last = scope.intern(runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
    let mut selected = None;

    for option in options.iter().copied() {
        if !scope.get(option).as_word().is_cons() {
            return Err(ObjectError::TypeError);
        }
        let fields = macro_list_to_handles(scope, option)?;
        let option_name = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
        if scope.get(option_name).as_word() != scope.get(method_combination_keyword).as_word() {
            continue;
        }
        if selected.is_some() || fields.len() < 2 {
            return Err(ObjectError::TypeError);
        }
        let combination_name = *fields.as_slice().get(1).ok_or(ObjectError::TypeError)?;
        if !matches!(
            ncl_object::classify_object(scope.context(), scope.get(combination_name).as_word()),
            ObjectRef::Symbol(_)
        ) {
            return Err(ObjectError::TypeError);
        }
        let name = symbol_name_string(scope.context(), scope.get(combination_name).as_word())?;
        let normalized = name.to_ascii_uppercase();
        let is_builtin_candidate = [
            "STANDARD", "+", "AND", "APPEND", "LIST", "MAX", "MIN", "NCONC", "OR", "PROGN",
        ]
        .contains(&normalized.as_str());
        let canonical_builtin = if is_builtin_candidate {
            let canonical_name = scope.intern(runtime, COMMON_LISP, &normalized)?;
            scope.get(canonical_name).as_word() == scope.get(combination_name).as_word()
        } else {
            false
        };
        let has_custom_definition = if canonical_builtin {
            false
        } else {
            let definition_key =
                scope.intern(runtime, "NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME)?;
            symbol_plist_property(scope, combination_name, definition_key)?.is_some()
        };
        let is_standard = normalized == "STANDARD" && canonical_builtin;
        let is_builtin = is_standard || canonical_builtin;
        let is_custom_short =
            short_combination_descriptor(scope, runtime, combination_name)?.is_some();
        if !is_builtin && !has_custom_definition {
            return Err(ObjectError::TypeError);
        }
        let mut combination_options = scope.root_many(&[]);
        let order = if is_standard {
            if fields.len() != 2 {
                return Err(ObjectError::TypeError);
            }
            most_specific_first
        } else if is_builtin || is_custom_short {
            if fields.len() > 3 {
                return Err(ObjectError::TypeError);
            }
            match fields.as_slice().get(2).copied() {
                None => most_specific_first,
                Some(order)
                    if scope.get(order).as_word() == scope.get(most_specific_first).as_word() =>
                {
                    most_specific_first
                }
                Some(order)
                    if scope.get(order).as_word() == scope.get(most_specific_last).as_word() =>
                {
                    most_specific_last
                }
                Some(_) => return Err(ObjectError::TypeError),
            }
        } else {
            for option in fields.as_slice().iter().copied().skip(2) {
                macro_push_handle(scope, &mut combination_options, option);
            }
            most_specific_first
        };
        let mut descriptor = scope.root_many(&[]);
        macro_push_handle(scope, &mut descriptor, combination_name);
        macro_push_handle(scope, &mut descriptor, order);
        let combination_options = scope.make_list(runtime, &combination_options)?;
        macro_push_handle(scope, &mut descriptor, combination_options);
        selected = Some(scope.make_list(runtime, &descriptor)?);
    }

    if let Some(descriptor) = selected {
        return Ok(descriptor);
    }
    let standard = scope.intern(runtime, COMMON_LISP, "STANDARD")?;
    let mut descriptor = scope.root_many(&[]);
    macro_push_handle(scope, &mut descriptor, standard);
    macro_push_handle(scope, &mut descriptor, most_specific_first);
    let no_options = scope.root(ncl_object::Local::from_word(Word::NIL));
    macro_push_handle(scope, &mut descriptor, no_options);
    scope.make_list(runtime, &descriptor)
}

/// CLHS DEFGENERIC: only `:METHOD` may be repeated, and
/// `:ARGUMENT-PRECEDENCE-ORDER` names every required parameter exactly once.
fn defgeneric_options_valid<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: ncl_object::Handle<'ctx>,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<bool, ObjectError> {
    let method = scope.intern(runtime, "KEYWORD", "METHOD")?;
    let declare = scope.intern(runtime, COMMON_LISP, "DECLARE")?;
    let precedence = scope.intern(runtime, "KEYWORD", "ARGUMENT-PRECEDENCE-ORDER")?;
    let mut seen: Vec<ncl_object::Handle<'ctx>> = Vec::new();
    for option in options.iter().copied() {
        let Ok(fields) = macro_list_to_handles(scope, option) else {
            return Ok(false);
        };
        let Some(name) = fields.as_slice().first().copied() else {
            return Ok(false);
        };
        let name_word = scope.get(name).as_word();
        if name_word == scope.get(method).as_word() || name_word == scope.get(declare).as_word() {
            continue;
        }
        if seen
            .iter()
            .any(|present| scope.get(*present).as_word() == name_word)
        {
            return Ok(false);
        }
        seen.push(name);
        if name_word != scope.get(precedence).as_word() {
            continue;
        }
        let order = fields
            .iter()
            .skip(1)
            .map(|handle| scope.get(*handle).as_word())
            .collect::<Vec<_>>();
        let lambda_list = scope.get(lambda_list).as_word();
        if precedence_positions(scope.context(), lambda_list, &order)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn defgeneric_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let form = scope.root(ncl_object::Local::from_word(args.required(0)?));
    let parts = macro_list_to_handles(&mut scope, form)?;
    let written_name = *parts.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let setf_generic = setf_generic_name(&mut scope, runtime, written_name)?;
    let name = setf_generic
        .as_ref()
        .map_or(written_name, |setf_name| setf_name.proxy);
    let Some(generic_lambda_list) = parts.as_slice().get(2).copied() else {
        return definition_error_expansion(&mut scope, runtime, name);
    };
    if macro_list_to_handles(&mut scope, generic_lambda_list).is_err() {
        return definition_error_expansion(&mut scope, runtime, name);
    }

    let options = parts.iter().skip(3).copied().collect::<Vec<_>>();
    if !defgeneric_options_valid(&mut scope, runtime, generic_lambda_list, &options)? {
        return definition_error_expansion(&mut scope, runtime, name);
    }
    let method_combination = defgeneric_method_combination(&mut scope, runtime, &options);
    let Some(method_combination) = unless_malformed(method_combination)? else {
        return definition_error_expansion(&mut scope, runtime, name);
    };
    let (progn, quoted_name, ensure_generic) =
        defgeneric_setup(&mut scope, runtime, name, generic_lambda_list)?;

    let Some(method_forms) = defgeneric_method_forms(&mut scope, runtime, written_name, &options)?
    else {
        return definition_error_expansion(&mut scope, runtime, name);
    };

    let [
        setf,
        get,
        combination_key,
        generic_lambda_key,
        precedence_key,
    ] = intern_names(&mut scope, runtime, DEFGENERIC_PLIST_NAMES)?;
    let quoted_key = quoted(&mut scope, runtime, combination_key)?;
    let get_place = make_form(&mut scope, runtime, &[get, quoted_name, quoted_key])?;
    let quoted_combination = quoted(&mut scope, runtime, method_combination)?;
    let quoted_generic_lambda_key = quoted(&mut scope, runtime, generic_lambda_key)?;
    let generic_lambda_place = make_form(
        &mut scope,
        runtime,
        &[get, quoted_name, quoted_generic_lambda_key],
    )?;
    let quoted_generic_lambda_list = quoted(&mut scope, runtime, generic_lambda_list)?;
    let precedence =
        defgeneric_argument_precedence(&mut scope, runtime, generic_lambda_list, &options)?;
    let quoted_precedence = quoted(&mut scope, runtime, precedence)?;
    let quoted_precedence_key = quoted(&mut scope, runtime, precedence_key)?;
    let precedence_place = make_form(
        &mut scope,
        runtime,
        &[get, quoted_name, quoted_precedence_key],
    )?;
    let set_method_combination = make_form(
        &mut scope,
        runtime,
        &[
            setf,
            get_place,
            quoted_combination,
            generic_lambda_place,
            quoted_generic_lambda_list,
            precedence_place,
            quoted_precedence,
        ],
    )?;

    let mut result = scope.root_many(&[]);
    macro_push_handle(&mut scope, &mut result, progn);
    // check-added-lines: allow(index) fixed form fields
    macro_push_handle(&mut scope, &mut result, ensure_generic);
    if setf_generic.is_some() {
        let alias = setf_generic_alias(&mut scope, runtime, written_name, name)?;
        macro_push_handle(&mut scope, &mut result, alias);
    }
    macro_push_handle(&mut scope, &mut result, set_method_combination);
    for method_form in method_forms.iter().copied() {
        macro_push_handle(&mut scope, &mut result, method_form);
    }
    let fdefinition = scope.intern(runtime, COMMON_LISP, "FDEFINITION")?;
    let generic_function = make_form(&mut scope, runtime, &[fdefinition, quoted_name])?;
    macro_push_handle(&mut scope, &mut result, generic_function);
    let expansion = scope.make_list(runtime, &result)?;
    Ok(scope.get(expansion).as_word())
}

fn defgeneric_setup<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    generic_lambda_list: ncl_object::Handle<'ctx>,
) -> Result<
    (
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
    ),
    ObjectError,
> {
    let defun = scope.intern(runtime, COMMON_LISP, "DEFUN")?;
    let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
    let define = scope.intern(runtime, COMMON_LISP, "%CLOS-DEFINE-GENERIC")?;
    let redefine = scope.intern(runtime, COMMON_LISP, "%CLOS-REDEFINE-GENERIC")?;
    let dispatch = scope.intern(runtime, COMMON_LISP, "%CLOS-DISPATCH")?;
    let fboundp = scope.intern(runtime, COMMON_LISP, "FBOUNDP")?;
    let if_symbol = scope.intern(runtime, COMMON_LISP, "IF")?;
    let args_symbol = scope.intern(runtime, COMMON_LISP, "ARGS")?;
    let rest = scope.intern(runtime, COMMON_LISP, "&REST")?;
    let quoted_name = quoted(scope, runtime, name)?;
    let quoted_lambda_list = quoted(scope, runtime, generic_lambda_list)?;
    let clear = make_form(scope, runtime, &[define, quoted_name, quoted_lambda_list])?;
    let redefine_call = make_form(scope, runtime, &[redefine, quoted_name, quoted_lambda_list])?;
    let dispatch_call = make_form(scope, runtime, &[dispatch, quoted_name, args_symbol])?;
    let lambda_list = make_form(scope, runtime, &[rest, args_symbol])?;
    let function = make_form(scope, runtime, &[defun, name, lambda_list, dispatch_call])?;
    let new_generic = make_form(scope, runtime, &[progn, function, clear])?;
    let function_is_bound = make_form(scope, runtime, &[fboundp, quoted_name])?;
    let ensure_generic = make_form(
        scope,
        runtime,
        &[if_symbol, function_is_bound, redefine_call, new_generic],
    )?;
    Ok((progn, quoted_name, ensure_generic))
}

fn defgeneric_method_forms<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<Option<ncl_object::HandleVec<'ctx>>, ObjectError> {
    let method_keyword = scope.intern(runtime, "KEYWORD", "METHOD")?;
    let declare = scope.intern(runtime, COMMON_LISP, "DECLARE")?;
    let standard_options = [
        "ARGUMENT-PRECEDENCE-ORDER",
        "DECLARE",
        "DOCUMENTATION",
        "GENERIC-FUNCTION-CLASS",
        "METHOD-CLASS",
        "METHOD-COMBINATION",
    ]
    .into_iter()
    .map(|option| scope.intern(runtime, "KEYWORD", option))
    .collect::<Result<Vec<_>, _>>()?;
    let defmethod = scope.intern(runtime, COMMON_LISP, "DEFMETHOD")?;
    let mut method_forms = scope.root_many(&[]);
    for option in options.iter().copied() {
        if !scope.get(option).as_word().is_cons() {
            return Ok(None);
        }
        let Ok(fields) = macro_list_to_handles(scope, option) else {
            return Ok(None);
        };
        let option_name = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
        let option_word = scope.get(option_name).as_word();
        if option_word == scope.get(method_keyword).as_word() {
            let mut method_form_values = scope.root_many(&[]);
            macro_push_handle(scope, &mut method_form_values, defmethod);
            macro_push_handle(scope, &mut method_form_values, name);
            for field in fields.iter().copied().skip(1) {
                macro_push_handle(scope, &mut method_form_values, field);
            }
            let method_form = scope.make_list(runtime, &method_form_values)?;
            let expansion = defmethod_macro_expansion(scope, runtime, method_form, true);
            let Some(expansion) = unless_malformed(expansion)? else {
                return Ok(None);
            };
            let expansion_forms = macro_list_to_handles(scope, expansion)?;
            for expanded_form in expansion_forms.iter().copied().skip(1) {
                macro_push_handle(scope, &mut method_forms, expanded_form);
            }
        } else if option_word != scope.get(declare).as_word()
            && !standard_options
                .iter()
                .any(|option| scope.get(*option).as_word() == option_word)
        {
            return Ok(None);
        }
    }
    Ok(Some(method_forms))
}

/// `None` when `result` rejects the shape of a form. An error that the form did
/// not cause, such as an exhausted heap, stays an error.
fn unless_malformed<T>(result: Result<T, ObjectError>) -> Result<Option<T>, ObjectError> {
    match result {
        Err(ObjectError::TypeError) => Ok(None),
        result => result.map(Some),
    }
}

fn definition_error_expansion<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Word, ObjectError> {
    let error = scope.intern(runtime, COMMON_LISP, "%CLOS-DEFINITION-ERROR")?;
    let quoted_name = quoted(scope, runtime, name)?;
    let expansion = make_form(scope, runtime, &[error, quoted_name])?;
    Ok(scope.get(expansion).as_word())
}

fn make_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    values: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut roots = scope.root_many(&[]);
    for value in values {
        macro_push_handle(scope, &mut roots, *value);
    }
    scope.make_list(runtime, &roots)
}

fn macro_list_to_handles<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    handle: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let word = scope.get(handle).as_word();
    scope.list_to_handle_vec(ncl_object::Local::from_word(word))
}

fn macro_push_handle<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    values: &mut ncl_object::HandleVec<'ctx>,
    handle: ncl_object::Handle<'ctx>,
) {
    let word = scope.get(handle).as_word();
    values.push(scope, ncl_object::Local::from_word(word));
}

fn macro_registrations() -> Vec<Registration> {
    let with_lambda_list = |lambda_list, name, callback| Registration {
        identifier: BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list,
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            callback,
            |args| {
                Ok((0..args.len())
                    .filter_map(|index| args.get(index))
                    .collect())
            },
        ),
    };
    let macro_registration = |name, callback| {
        with_lambda_list(
            LambdaList::with_rest(&[MACRO_FORM], MACRO_ENV),
            name,
            callback,
        )
    };
    vec![
        macro_registration("DEFCLASS", defclass_macro_builtin),
        macro_registration("DEFGENERIC", defgeneric_macro_builtin),
        macro_registration(
            "DEFINE-METHOD-COMBINATION",
            define_method_combination_macro_builtin,
        ),
        macro_registration("DEFMETHOD", defmethod_macro_builtin),
        with_lambda_list(
            LambdaList::fixed(&[MACRO_FORM, MACRO_ENV]),
            "DEFSTRUCT",
            defstruct_macro_builtin,
        ),
    ]
}

#[cfg(test)]
#[path = "tests/definition_macro_tests.rs"]
mod definition_macro_tests;
