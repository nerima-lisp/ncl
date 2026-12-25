fn evaluate_form_in_bindings<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
    bindings: &[(ncl_object::Handle<'ctx>, ncl_object::Handle<'ctx>)],
    caller: &mut C,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let quote = scope.intern(runtime, COMMON_LISP, "QUOTE")?;
    let mut binding_forms = scope.root_many(&[]);
    for (variable, value) in bindings.iter().copied() {
        let mut quoted_value = scope.root_many(&[]);
        dispatch_push_handle(scope, &mut quoted_value, quote);
        dispatch_push_handle(scope, &mut quoted_value, value);
        let quoted_value = scope.make_list(runtime, &quoted_value)?;
        let mut binding = scope.root_many(&[]);
        dispatch_push_handle(scope, &mut binding, variable);
        dispatch_push_handle(scope, &mut binding, quoted_value);
        let binding = scope.make_list(runtime, &binding)?;
        dispatch_push_handle(scope, &mut binding_forms, binding);
    }
    let bindings = scope.make_list(runtime, &binding_forms)?;
    let let_star = scope.intern(runtime, COMMON_LISP, "LET*")?;
    let mut evaluation = scope.root_many(&[]);
    dispatch_push_handle(scope, &mut evaluation, let_star);
    dispatch_push_handle(scope, &mut evaluation, bindings);
    dispatch_push_handle(scope, &mut evaluation, form);
    let evaluation = scope.make_list(runtime, &evaluation)?;
    let eval_name = scope.intern(runtime, COMMON_LISP, "EVAL")?;
    let eval = scope.root(Local::from_word(symbol_function(
        scope.context(),
        scope.get(eval_name).as_word(),
    )?));
    let arguments = scope.root_many(&[Local::from_word(scope.get(evaluation).as_word())]);
    let mut values = MultipleValues::default();
    scope.call_function(runtime, eval, &arguments, caller, &mut values)
}

#[derive(Clone, Copy)]
enum ArgumentLambdaListMode {
    Required,
    Optional,
    Key,
    Aux,
}

struct ArgumentLambdaSections<'ctx> {
    whole: Option<ncl_object::Handle<'ctx>>,
    required: Vec<ncl_object::Handle<'ctx>>,
    optional: Vec<OptionalArgument<'ctx>>,
    rest: Option<ncl_object::Handle<'ctx>>,
    keys: Vec<KeyArgument<'ctx>>,
    has_key: bool,
}

#[derive(Clone, Copy)]
struct OptionalArgument<'ctx> {
    variable: ncl_object::Handle<'ctx>,
    init_form: Option<ncl_object::Handle<'ctx>>,
    supplied_p: Option<ncl_object::Handle<'ctx>>,
    supplied_p_keyword: Option<ncl_object::Handle<'ctx>>,
}

#[derive(Clone, Copy)]
struct KeyArgument<'ctx> {
    variable: ncl_object::Handle<'ctx>,
    keyword: ncl_object::Handle<'ctx>,
    init_form: Option<ncl_object::Handle<'ctx>>,
    supplied_p: Option<ncl_object::Handle<'ctx>>,
    supplied_p_keyword: Option<ncl_object::Handle<'ctx>>,
}

fn split_arguments_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: &ncl_object::HandleVec<'ctx>,
    allow_whole: bool,
) -> Result<ArgumentLambdaSections<'ctx>, ObjectError> {
    let [whole, optional, rest, body, key, allow_other_keys, aux] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "&WHOLE"),
            (COMMON_LISP, "&OPTIONAL"),
            (COMMON_LISP, "&REST"),
            (COMMON_LISP, "&BODY"),
            (COMMON_LISP, "&KEY"),
            (COMMON_LISP, "&ALLOW-OTHER-KEYS"),
            (COMMON_LISP, "&AUX"),
        ],
    )?;
    let whole_parameter = if lambda_list
        .as_slice()
        .first()
        .is_some_and(|field| scope.get(*field).as_word() == scope.get(whole).as_word())
    {
        if !allow_whole {
            return Err(ObjectError::TypeError);
        }
        Some(*lambda_list.as_slice().get(1).ok_or(ObjectError::TypeError)?)
    } else {
        None
    };
    let mut index = whole_parameter.map_or(0, |_| 2);
    let mut required = Vec::new();
    let mut optional_parameters = Vec::new();
    let mut keys = Vec::new();
    let mut rest_parameter = None;
    let mut mode = ArgumentLambdaListMode::Required;
    let mut has_key = false;
    while let Some(&parameter) = lambda_list.as_slice().get(index) {
        let word = scope.get(parameter).as_word();
        if word == scope.get(optional).as_word() {
            mode = ArgumentLambdaListMode::Optional;
            index += 1;
            continue;
        }
        if word == scope.get(rest).as_word() || word == scope.get(body).as_word() {
            rest_parameter = Some(
                *lambda_list
                    .as_slice()
                    .get(index + 1)
                    .ok_or(ObjectError::TypeError)?,
            );
            index += 2;
            continue;
        }
        if word == scope.get(key).as_word() {
            mode = ArgumentLambdaListMode::Key;
            has_key = true;
            index += 1;
            continue;
        }
        if word == scope.get(aux).as_word() {
            mode = ArgumentLambdaListMode::Aux;
            index += 1;
            continue;
        }
        if word == scope.get(allow_other_keys).as_word() {
            index += 1;
            continue;
        }
        if matches!(
            ncl_object::classify_object(scope.context(), word),
            ncl_object::ObjectRef::Symbol(_)
        ) && symbol_name_string(scope.context(), word)?.starts_with('&')
        {
            return Err(ObjectError::TypeError);
        }
        match mode {
            ArgumentLambdaListMode::Required => required.push(parameter),
            ArgumentLambdaListMode::Optional => {
                optional_parameters.push(optional_argument(scope, parameter)?);
            }
            ArgumentLambdaListMode::Key => {
                keys.push(key_argument(scope, runtime, parameter)?);
            }
            ArgumentLambdaListMode::Aux => {}
        }
        index += 1;
    }
    if allow_whole {
        assign_optional_supplied_p_keywords(scope, runtime, &keys, &mut optional_parameters)?;
        assign_supplied_p_keywords(scope, runtime, &mut keys)?;
    }
    Ok(ArgumentLambdaSections {
        whole: whole_parameter,
        required,
        optional: optional_parameters,
        rest: rest_parameter,
        keys,
        has_key,
    })
}

fn optional_argument<'ctx>(
    scope: &mut Scope<'ctx>,
    parameter: ncl_object::Handle<'ctx>,
) -> Result<OptionalArgument<'ctx>, ObjectError> {
    let parameter_fields = if scope.get(parameter).as_word().is_cons() {
        Some(dispatch_list_to_handles(scope, parameter)?)
    } else {
        None
    };
    let variable = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().first().copied())
        .unwrap_or(parameter);
    let init_form = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().get(1).copied());
    let supplied_p = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().get(2).copied());
    Ok(OptionalArgument {
        variable,
        init_form,
        supplied_p,
        supplied_p_keyword: None,
    })
}

fn assign_optional_supplied_p_keywords<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    keys: &[KeyArgument<'ctx>],
    optional: &mut [OptionalArgument<'ctx>],
) -> Result<(), ObjectError> {
    let mut occupied = keys
        .iter()
        .map(|parameter| scope.get(parameter.keyword).as_word())
        .collect::<Vec<_>>();
    for (index, parameter) in optional.iter_mut().enumerate() {
        if parameter.supplied_p.is_none() {
            continue;
        }
        let indicator = unique_internal_keyword(
            scope,
            runtime,
            &format!("NCL-DMC-OPTIONAL-SUPPLIED-P-{index}"),
            &occupied,
        )?;
        occupied.push(scope.get(indicator).as_word());
        parameter.supplied_p_keyword = Some(indicator);
    }
    Ok(())
}

fn assign_supplied_p_keywords<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    keys: &mut [KeyArgument<'ctx>],
) -> Result<(), ObjectError> {
    let key_indicators = keys
        .iter()
        .map(|parameter| scope.get(parameter.keyword).as_word())
        .collect::<Vec<_>>();
    let mut supplied_p_indicators = Vec::new();
    for (key_index, parameter) in keys.iter_mut().enumerate() {
        if parameter.supplied_p.is_none() {
            continue;
        }
        let indicator = supplied_p_indicator(
            scope,
            runtime,
            key_index,
            &key_indicators,
            &supplied_p_indicators,
        )?;
        supplied_p_indicators.push(scope.get(indicator).as_word());
        parameter.supplied_p_keyword = Some(indicator);
    }
    Ok(())
}

fn key_argument<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameter: ncl_object::Handle<'ctx>,
) -> Result<KeyArgument<'ctx>, ObjectError> {
    let word = scope.get(parameter).as_word();
    let parameter_fields = if word.is_cons() {
        let fields = dispatch_list_to_handles(scope, parameter)?;
        Some(fields)
    } else {
        None
    };
    let first = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().first().copied())
        .unwrap_or(parameter);
    let first_word = scope.get(first).as_word();
    let (variable, keyword_name) = if first_word.is_cons() {
        let fields = dispatch_list_to_handles(scope, first)?;
        let [keyword_name, variable, ..] = fields.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        (*variable, *keyword_name)
    } else {
        (first, first)
    };
    let init_form = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().get(1).copied());
    let supplied_p = parameter_fields
        .as_ref()
        .and_then(|fields| fields.as_slice().get(2).copied());
    let keyword = if scope.get(keyword_name).as_word().is_cons() {
        let fields = dispatch_list_to_handles(scope, keyword_name)?;
        *fields.as_slice().first().ok_or(ObjectError::TypeError)?
    } else {
        let name = symbol_name_string(scope.context(), scope.get(keyword_name).as_word())?;
        scope.intern(runtime, "KEYWORD", &name)?
    };
    Ok(KeyArgument {
        variable,
        keyword,
        init_form,
        supplied_p,
        supplied_p_keyword: None,
    })
}

fn supplied_p_indicator<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    key_index: usize,
    key_indicators: &[Word],
    previous_indicators: &[Word],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let base = format!("NCL-DMC-SUPPLIED-P-{key_index}");
    let occupied = key_indicators
        .iter()
        .chain(previous_indicators)
        .copied()
        .collect::<Vec<_>>();
    unique_internal_keyword(scope, runtime, &base, &occupied)
}

fn unique_internal_keyword<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    base: &str,
    occupied: &[Word],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut suffix = 0usize;
    loop {
        let name = if suffix == 0 {
            base.to_owned()
        } else {
            format!("{base}-{suffix}")
        };
        let indicator = scope.intern(runtime, "KEYWORD", &name)?;
        let word = scope.get(indicator).as_word();
        if !occupied.contains(&word) {
            return Ok(indicator);
        }
        suffix += 1;
    }
}
