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
    let mut specificity = Vec::with_capacity(specializers.len());
    for (specializer, argument) in specializers.iter().zip(arguments) {
        let fields = form_elements(ctx, *specializer)?;
        let designator = *fields.get(1).ok_or(ObjectError::TypeError)?;
        if let Some(value) = dispatch_eql_specializer(ctx, designator)? {
            if !ncl_lib_numbers::eql_words(ctx, *argument, value) {
                return Ok(None);
            }
            specificity.push(usize::MAX);
            continue;
        }
        if designator == Word::TRUE || symbol_name_string(ctx, designator)? == "T" {
            specificity.push(0);
            continue;
        }
        let expected = class_designator(ctx, runtime, designator)?;
        let actual = class_of(ctx, runtime, *argument)?;
        if !class_is_subclass(ctx, actual, expected)? {
            return Ok(None);
        }
        let precedence = mop::class_precedence_order(ctx, actual)?;
        let rank = precedence
            .iter()
            .position(|class| *class == expected)
            .ok_or(ObjectError::Layout)?;
        specificity.push(precedence.len() - rank);
    }
    Ok(Some(specificity))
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

#[derive(Clone, Copy)]
enum ArgumentLambdaListMode {
    Required,
    Optional,
    Key,
    Aux,
}

struct ArgumentLambdaSections<'ctx> {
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
    let whole = scope.intern(runtime, COMMON_LISP, "&WHOLE")?;
    let optional = scope.intern(runtime, COMMON_LISP, "&OPTIONAL")?;
    let rest = scope.intern(runtime, COMMON_LISP, "&REST")?;
    let body = scope.intern(runtime, COMMON_LISP, "&BODY")?;
    let key = scope.intern(runtime, COMMON_LISP, "&KEY")?;
    let allow_other_keys = scope.intern(runtime, COMMON_LISP, "&ALLOW-OTHER-KEYS")?;
    let aux = scope.intern(runtime, COMMON_LISP, "&AUX")?;
    let mut index = if lambda_list
        .as_slice()
        .first()
        .is_some_and(|field| scope.get(*field).as_word() == scope.get(whole).as_word())
    {
        if !allow_whole || lambda_list.len() < 2 {
            return Err(ObjectError::TypeError);
        }
        2
    } else {
        0
    };
    let mut required = Vec::new();
    let mut optional_parameters = Vec::new();
    let mut keys = Vec::new();
    let mut rest_parameter = None;
    let mut mode = ArgumentLambdaListMode::Required;
    let mut has_key = false;
    while index < lambda_list.len() {
        let parameter = *lambda_list
            .as_slice()
            .get(index)
            .ok_or(ObjectError::TypeError)?;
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
        (
            *fields.as_slice().get(1).ok_or(ObjectError::TypeError)?,
            *fields.as_slice().first().ok_or(ObjectError::TypeError)?,
        )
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
