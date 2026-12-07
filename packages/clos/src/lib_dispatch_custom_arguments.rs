use super::lib_dispatch_custom::{
    argument_nth_form, argument_nthcdr_form, argument_optional_supplied_form, make_form, quote_form,
};
use super::{
    COMMON_LISP, Local, MultipleValues, ObjectError, Runtime, Scope, Word,
    dispatch_list_to_handles, dispatch_push_handle, gensym, intern_names, macro_list_to_handles,
    macro_push_handle, symbol_function, symbol_name_string,
};

struct MappedCustomArguments<'ctx> {
    forms: ncl_object::HandleVec<'ctx>,
    optional_supplied: ncl_object::HandleVec<'ctx>,
    bindings: Vec<(ncl_object::Handle<'ctx>, ncl_object::Handle<'ctx>)>,
}

#[derive(PartialEq, Eq)]
enum MethodArgumentListPhase {
    Required,
    Optional,
    Key,
}

struct MethodCombinationArgumentList<'ctx> {
    whole_name: ncl_object::Handle<'ctx>,
    rest_name: ncl_object::Handle<'ctx>,
    optional_name: ncl_object::Handle<'ctx>,
    key_name: ncl_object::Handle<'ctx>,
    aux_name: ncl_object::Handle<'ctx>,
    allow_name: ncl_object::Handle<'ctx>,
    output: ncl_object::HandleVec<'ctx>,
    whole: Option<ncl_object::Handle<'ctx>>,
    phase: MethodArgumentListPhase,
    aux_seen: bool,
    allow_seen: bool,
    supplied_parameters_appended: bool,
    key_index: usize,
    optional_index: usize,
    optional_supplied_parameters: ncl_object::HandleVec<'ctx>,
}

pub fn custom_arguments_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    definition: &ncl_object::HandleVec<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let [arguments_keyword, generic_function_keyword] = intern_names(
        scope,
        runtime,
        [("KEYWORD", "ARGUMENTS"), ("KEYWORD", "GENERIC-FUNCTION")],
    )?;
    for form in definition
        .as_slice()
        .get(4..)
        .ok_or(ObjectError::TypeError)?
    {
        let form_word = scope.get(*form).as_word();
        if !form_word.is_cons() {
            break;
        }
        let fields = dispatch_list_to_handles(scope, *form)?;
        let Some(operator) = fields.as_slice().first().copied() else {
            break;
        };
        let operator_word = scope.get(operator).as_word();
        if operator_word == scope.get(arguments_keyword).as_word() {
            let mut lambda_list = scope.root_many(&[]);
            for argument in fields.as_slice().iter().copied().skip(1) {
                dispatch_push_handle(scope, &mut lambda_list, argument);
            }
            return Ok(Some(scope.make_list(runtime, &lambda_list)?));
        }
        if operator_word != scope.get(generic_function_keyword).as_word() {
            break;
        }
    }
    Ok(None)
}

pub fn map_custom_arguments<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments_lambda_list: ncl_object::Handle<'ctx>,
    generic_lambda_list: ncl_object::Handle<'ctx>,
    arguments_symbol: ncl_object::Handle<'ctx>,
    caller: &mut C,
) -> Result<(ncl_object::Handle<'ctx>, ncl_object::HandleVec<'ctx>), ObjectError> {
    let generic_lambda_list =
        scope.list_to_handle_vec(Local::from_word(scope.get(generic_lambda_list).as_word()))?;
    let generic_sections =
        split_arguments_lambda_list(scope, runtime, &generic_lambda_list, false)?;
    let arguments_lambda_list =
        scope.list_to_handle_vec(Local::from_word(scope.get(arguments_lambda_list).as_word()))?;
    let argument_sections =
        split_arguments_lambda_list(scope, runtime, &arguments_lambda_list, true)?;
    let mut mapped = MappedCustomArguments {
        forms: scope.root_many(&[]),
        optional_supplied: scope.root_many(&[]),
        bindings: Vec::new(),
    };
    for (index, parameter) in argument_sections.required.iter().copied().enumerate() {
        let form = if index < generic_sections.required.len() {
            argument_nth_form(scope, runtime, arguments_symbol, index)?
        } else {
            quote_form(scope, runtime, Word::NIL)?
        };
        dispatch_push_handle(scope, &mut mapped.forms, form);
        mapped.bindings.push((parameter, form));
    }

    let optional_start = generic_sections.required.len();
    for (index, parameter) in argument_sections.optional.iter().copied().enumerate() {
        let corresponding_optional = index < generic_sections.optional.len();
        let form = if corresponding_optional {
            argument_nth_form(scope, runtime, arguments_symbol, optional_start + index)?
        } else {
            match parameter.init_form {
                Some(init_form) => {
                    evaluate_form_in_bindings(scope, runtime, init_form, &mapped.bindings, caller)?
                }
                None => scope.root(Local::from_word(Word::NIL)),
            }
        };
        dispatch_push_handle(scope, &mut mapped.forms, form);
        mapped.bindings.push((parameter.variable, form));
        if let Some(supplied_p) = parameter.supplied_p {
            let supplied_form = if corresponding_optional {
                argument_optional_supplied_form(
                    scope,
                    runtime,
                    arguments_symbol,
                    optional_start + index,
                )?
            } else {
                scope.root(Local::from_word(Word::NIL))
            };
            let supplied_keyword = parameter.supplied_p_keyword.ok_or(ObjectError::TypeError)?;
            dispatch_push_handle(scope, &mut mapped.optional_supplied, supplied_keyword);
            dispatch_push_handle(scope, &mut mapped.optional_supplied, supplied_form);
            mapped.bindings.push((supplied_p, supplied_form));
        }
    }
    let keyword_start = generic_sections
        .required
        .len()
        .saturating_add(generic_sections.optional.len());
    if let Some(rest_parameter) = argument_sections.rest {
        let rest_form = argument_nthcdr_form(scope, runtime, arguments_symbol, keyword_start)?;
        dispatch_push_handle(scope, &mut mapped.forms, rest_form);
        mapped.bindings.push((rest_parameter, rest_form));
    }
    for argument in mapped.optional_supplied.iter().copied() {
        dispatch_push_handle(scope, &mut mapped.forms, argument);
    }
    map_key_arguments(
        scope,
        runtime,
        arguments_symbol,
        keyword_start,
        &argument_sections,
        &mut mapped,
        caller,
    )?;
    Ok((arguments_symbol, mapped.forms))
}

fn map_key_arguments<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: ncl_object::Handle<'ctx>,
    keyword_start: usize,
    argument_sections: &ArgumentLambdaSections<'ctx>,
    output: &mut MappedCustomArguments<'ctx>,
    caller: &mut C,
) -> Result<(), ObjectError> {
    if !argument_sections.has_key {
        return Ok(());
    }
    let [getf, eq, not] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "GETF"),
            (COMMON_LISP, "EQ"),
            (COMMON_LISP, "NOT"),
        ],
    )?;
    for parameter in argument_sections.keys.iter().copied() {
        let rest = argument_nthcdr_form(scope, runtime, arguments, keyword_start)?;
        let sentinel = gensym(scope, runtime)?;
        let sentinel_form = quote_form(scope, runtime, scope.get(sentinel).as_word())?;
        let getf_with_sentinel = make_form(
            scope,
            runtime,
            &[getf, rest, parameter.keyword, sentinel_form],
        )?;
        let equal_to_sentinel =
            make_form(scope, runtime, &[eq, getf_with_sentinel, sentinel_form])?;
        let present = make_form(scope, runtime, &[not, equal_to_sentinel])?;
        let value = make_form(scope, runtime, &[getf, rest, parameter.keyword])?;
        let default = if let Some(init_form) = parameter.init_form {
            evaluate_form_in_bindings(scope, runtime, init_form, &output.bindings, caller)?
        } else {
            scope.root(Local::from_word(Word::NIL))
        };
        let if_symbol = scope.intern(runtime, COMMON_LISP, "IF")?;
        let value_form = make_form(scope, runtime, &[if_symbol, present, value, default])?;
        dispatch_push_handle(scope, &mut output.forms, parameter.keyword);
        dispatch_push_handle(scope, &mut output.forms, value_form);
        output.bindings.push((parameter.variable, value_form));
        if let Some(supplied_p) = parameter.supplied_p {
            let supplied_p_keyword = parameter.supplied_p_keyword.ok_or(ObjectError::TypeError)?;
            dispatch_push_handle(scope, &mut output.forms, supplied_p_keyword);
            dispatch_push_handle(scope, &mut output.forms, present);
            output.bindings.push((supplied_p, present));
        }
    }
    Ok(())
}

pub fn method_combination_argument_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: ncl_object::Handle<'ctx>,
) -> Result<(ncl_object::Handle<'ctx>, Option<ncl_object::Handle<'ctx>>), ObjectError> {
    let fields = macro_list_to_handles(scope, lambda_list)?;
    let sections = split_arguments_lambda_list(scope, runtime, &fields, true)?;
    let mut argument_list = MethodCombinationArgumentList {
        whole_name: scope.intern(runtime, COMMON_LISP, "&WHOLE")?,
        rest_name: scope.intern(runtime, COMMON_LISP, "&REST")?,
        optional_name: scope.intern(runtime, COMMON_LISP, "&OPTIONAL")?,
        key_name: scope.intern(runtime, COMMON_LISP, "&KEY")?,
        aux_name: scope.intern(runtime, COMMON_LISP, "&AUX")?,
        allow_name: scope.intern(runtime, COMMON_LISP, "&ALLOW-OTHER-KEYS")?,
        output: scope.root_many(&[]),
        whole: None,
        phase: MethodArgumentListPhase::Required,
        aux_seen: false,
        allow_seen: false,
        supplied_parameters_appended: false,
        key_index: 0,
        optional_index: 0,
        optional_supplied_parameters: scope.root_many(&[]),
    };
    let mut index = 0;
    while let Some(&field) = fields.as_slice().get(index) {
        let word = scope.get(field).as_word();
        if append_whole_or_rest_clause(scope, &fields, field, &mut index, &mut argument_list)? {
            continue;
        }
        if append_aux_or_allow_clause(scope, field, &mut index, &mut argument_list) {
            continue;
        }
        if argument_list.phase == MethodArgumentListPhase::Optional
            && !argument_list.aux_seen
            && word != scope.get(argument_list.key_name).as_word()
            && word != scope.get(argument_list.allow_name).as_word()
        {
            let parameter = *sections
                .optional
                .get(argument_list.optional_index)
                .ok_or(ObjectError::TypeError)?;
            argument_list.optional_index += 1;
            if append_method_combination_optional_parameter(
                scope,
                runtime,
                parameter,
                &mut argument_list.output,
                &mut argument_list.optional_supplied_parameters,
            )? {
                index += 1;
                continue;
            }
        }
        if argument_list.phase == MethodArgumentListPhase::Key
            && !argument_list.aux_seen
            && word != scope.get(argument_list.allow_name).as_word()
        {
            let parameter = *sections
                .keys
                .get(argument_list.key_index)
                .ok_or(ObjectError::TypeError)?;
            argument_list.key_index += 1;
            if append_method_combination_key_parameter(
                scope,
                runtime,
                parameter,
                field,
                &mut argument_list.output,
            )? {
                index += 1;
                continue;
            }
        }
        macro_push_handle(scope, &mut argument_list.output, field);
        if word == scope.get(argument_list.optional_name).as_word() {
            argument_list.phase = MethodArgumentListPhase::Optional;
        }
        if word == scope.get(argument_list.key_name).as_word() {
            argument_list.phase = MethodArgumentListPhase::Key;
        }
        argument_list.allow_seen |= word == scope.get(argument_list.allow_name).as_word();
        index += 1;
    }
    finish_optional_supplied_parameters(
        scope,
        &mut argument_list.output,
        &argument_list.optional_supplied_parameters,
        argument_list.key_name,
        &mut argument_list.phase,
        &mut argument_list.supplied_parameters_appended,
        true,
    );
    if argument_list.phase == MethodArgumentListPhase::Key && !argument_list.allow_seen {
        macro_push_handle(scope, &mut argument_list.output, argument_list.allow_name);
    }
    Ok((
        scope.make_list(runtime, &argument_list.output)?,
        argument_list.whole,
    ))
}

fn append_whole_or_rest_clause<'ctx>(
    scope: &mut Scope<'ctx>,
    fields: &ncl_object::HandleVec<'ctx>,
    field: ncl_object::Handle<'ctx>,
    index: &mut usize,
    arguments: &mut MethodCombinationArgumentList<'ctx>,
) -> Result<bool, ObjectError> {
    let word = scope.get(field).as_word();
    if word == scope.get(arguments.whole_name).as_word() {
        if *index != 0 {
            return Err(ObjectError::TypeError);
        }
        arguments.whole = Some(
            *fields
                .as_slice()
                .get(*index + 1)
                .ok_or(ObjectError::TypeError)?,
        );
        *index += 2;
        return Ok(true);
    }
    if word != scope.get(arguments.rest_name).as_word() {
        return Ok(false);
    }
    if arguments.phase == MethodArgumentListPhase::Required {
        macro_push_handle(scope, &mut arguments.output, arguments.optional_name);
        arguments.phase = MethodArgumentListPhase::Optional;
    }
    macro_push_handle(
        scope,
        &mut arguments.output,
        *fields
            .as_slice()
            .get(*index + 1)
            .ok_or(ObjectError::TypeError)?,
    );
    *index += 2;
    Ok(true)
}

fn append_aux_or_allow_clause<'ctx>(
    scope: &mut Scope<'ctx>,
    field: ncl_object::Handle<'ctx>,
    index: &mut usize,
    arguments: &mut MethodCombinationArgumentList<'ctx>,
) -> bool {
    let word = scope.get(field).as_word();
    if word == scope.get(arguments.aux_name).as_word() {
        finish_optional_supplied_parameters(
            scope,
            &mut arguments.output,
            &arguments.optional_supplied_parameters,
            arguments.key_name,
            &mut arguments.phase,
            &mut arguments.supplied_parameters_appended,
            true,
        );
        if arguments.phase == MethodArgumentListPhase::Key && !arguments.allow_seen {
            macro_push_handle(scope, &mut arguments.output, arguments.allow_name);
            arguments.allow_seen = true;
        }
        macro_push_handle(scope, &mut arguments.output, field);
        arguments.aux_seen = true;
        *index += 1;
        return true;
    }
    if word != scope.get(arguments.allow_name).as_word() {
        return false;
    }
    finish_optional_supplied_parameters(
        scope,
        &mut arguments.output,
        &arguments.optional_supplied_parameters,
        arguments.key_name,
        &mut arguments.phase,
        &mut arguments.supplied_parameters_appended,
        false,
    );
    macro_push_handle(scope, &mut arguments.output, field);
    arguments.allow_seen = true;
    *index += 1;
    true
}

fn finish_optional_supplied_parameters<'ctx>(
    scope: &mut Scope<'ctx>,
    output: &mut ncl_object::HandleVec<'ctx>,
    parameters: &ncl_object::HandleVec<'ctx>,
    key_name: ncl_object::Handle<'ctx>,
    phase: &mut MethodArgumentListPhase,
    appended: &mut bool,
    synthesize_key: bool,
) {
    if *appended {
        return;
    }
    if synthesize_key && !parameters.is_empty() && *phase != MethodArgumentListPhase::Key {
        macro_push_handle(scope, output, key_name);
        *phase = MethodArgumentListPhase::Key;
    }
    append_optional_supplied_parameters(scope, output, parameters);
    *appended = true;
}

fn append_method_combination_optional_parameter<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameter: OptionalArgument<'ctx>,
    output: &mut ncl_object::HandleVec<'ctx>,
    supplied_parameters: &mut ncl_object::HandleVec<'ctx>,
) -> Result<bool, ObjectError> {
    let Some(supplied_p) = parameter.supplied_p else {
        return Ok(false);
    };
    let parameter_form = optional_parameter_without_supplied_p(scope, runtime, parameter)?;
    macro_push_handle(scope, output, parameter_form);
    let indicator = parameter.supplied_p_keyword.ok_or(ObjectError::TypeError)?;
    let specifier = make_form(scope, runtime, &[indicator, supplied_p])?;
    let supplied_p_parameter = make_form(scope, runtime, &[specifier])?;
    macro_push_handle(scope, supplied_parameters, supplied_p_parameter);
    Ok(true)
}

fn append_method_combination_key_parameter<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameter: KeyArgument<'ctx>,
    field: ncl_object::Handle<'ctx>,
    output: &mut ncl_object::HandleVec<'ctx>,
) -> Result<bool, ObjectError> {
    let Some(supplied_p) = parameter.supplied_p else {
        return Ok(false);
    };
    let key_fields = macro_list_to_handles(scope, field)?;
    let [variable, init_form, _, ..] = key_fields.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let original_parameter = make_form(scope, runtime, &[*variable, *init_form])?;
    macro_push_handle(scope, output, original_parameter);
    let supplied_p_keyword = parameter.supplied_p_keyword.ok_or(ObjectError::TypeError)?;
    let supplied_p_specifier = make_form(scope, runtime, &[supplied_p_keyword, supplied_p])?;
    let supplied_p_parameter = make_form(scope, runtime, &[supplied_p_specifier])?;
    macro_push_handle(scope, output, supplied_p_parameter);
    Ok(true)
}

fn optional_parameter_without_supplied_p<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameter: OptionalArgument<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut fields = scope.root_many(&[]);
    macro_push_handle(scope, &mut fields, parameter.variable);
    if let Some(init_form) = parameter.init_form {
        macro_push_handle(scope, &mut fields, init_form);
    }
    scope.make_list(runtime, &fields)
}

fn append_optional_supplied_parameters<'ctx>(
    scope: &mut Scope<'ctx>,
    output: &mut ncl_object::HandleVec<'ctx>,
    parameters: &ncl_object::HandleVec<'ctx>,
) {
    for parameter in parameters.iter().copied() {
        macro_push_handle(scope, output, parameter);
    }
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
