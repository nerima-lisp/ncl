use super::{
    BuiltinArgs, COMMON_LISP, Local, METHOD_COMBINATION_DEFINITION_KEY_NAME,
    METHOD_COMBINATION_FUNCTION_KEY_NAME, MultipleValues, ObjectError, ObjectRef, Runtime,
    SHORT_METHOD_COMBINATION_KEY_NAME, Scope, ThreadContext, Word, gensym, intern_names,
    macro_list_to_handles, macro_push_handle, make_form, quoted, set_symbol_plist_property,
    symbol_name_string, symbol_plist_property,
};

static METHOD_COMBINATION_FUNCTION_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Copy)]
struct LongFormMethodCombinationDefinition<'a, 'ctx> {
    function: ncl_object::Handle<'ctx>,
    apply: ncl_object::Handle<'ctx>,
    lambda: ncl_object::Handle<'ctx>,
    combination_lambda_list: ncl_object::Handle<'ctx>,
    options: ncl_object::Handle<'ctx>,
    groups: ncl_object::Handle<'ctx>,
    unmatched_methods: ncl_object::Handle<'ctx>,
    generic_function: ncl_object::Handle<'ctx>,
    whole_form: ncl_object::Handle<'ctx>,
    mapped_arguments: ncl_object::Handle<'ctx>,
    group_specs: &'a ncl_object::HandleVec<'ctx>,
    arguments_lambda_list: Option<ncl_object::Handle<'ctx>>,
    generic_function_variable: Option<ncl_object::Handle<'ctx>>,
    body_forms: &'a [ncl_object::Handle<'ctx>],
}

struct MethodGroupOptions<'ctx> {
    order: Option<ncl_object::Handle<'ctx>>,
    required: Option<ncl_object::Handle<'ctx>>,
}

struct LongFormMethodCombinationClauses<'ctx> {
    arguments_lambda_list: Option<ncl_object::Handle<'ctx>>,
    generic_function_variable: Option<ncl_object::Handle<'ctx>>,
    body_start: usize,
}

pub fn define_method_combination_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let form = scope.root(Local::from_word(args.required(0)?));
    let parts = macro_list_to_handles(&mut scope, form)?;
    let name = *parts.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let _ = symbol_name_string(scope.context(), scope.get(name).as_word())?;
    if is_short_method_combination(&scope, &parts) {
        let expansion = short_form_method_combination(&mut scope, runtime, name, form, &parts)?;
        return Ok(scope.get(expansion).as_word());
    }
    let lambda_list = *parts.as_slice().get(2).ok_or(ObjectError::TypeError)?;
    macro_list_to_handles(&mut scope, lambda_list)?;
    let group_specs = *parts.as_slice().get(3).ok_or(ObjectError::TypeError)?;
    let group_specs = macro_list_to_handles(&mut scope, group_specs)?;
    let groups_arg = scope.intern(runtime, "NCL", "GROUPS")?;
    let unmatched_methods_arg = gensym(&mut scope, runtime)?;
    let clauses = long_form_method_combination_clauses(&mut scope, runtime, &parts)?;
    let body_forms = parts
        .as_slice()
        .iter()
        .copied()
        .skip(clauses.body_start)
        .collect::<Vec<_>>();
    let function_id =
        METHOD_COMBINATION_FUNCTION_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let function_name = scope.intern(
        runtime,
        "NCL",
        &format!("%CLOS-METHOD-COMBINATION-{function_id}"),
    )?;
    let [
        options_arg,
        lambda,
        function,
        apply,
        generic_function_arg,
        whole_form_arg,
        mapped_arguments_arg,
    ] = intern_names(
        &mut scope,
        runtime,
        [
            ("NCL", "OPTIONS"),
            (COMMON_LISP, "LAMBDA"),
            (COMMON_LISP, "FUNCTION"),
            (COMMON_LISP, "APPLY"),
            ("NCL", "GENERIC-FUNCTION"),
            ("NCL", "WHOLE-FORM"),
            ("NCL", "MAPPED-ARGUMENTS"),
        ],
    )?;
    let body = long_form_method_combination_helper_body(
        &mut scope,
        runtime,
        LongFormMethodCombinationDefinition {
            function,
            apply,
            lambda,
            combination_lambda_list: lambda_list,
            options: options_arg,
            groups: groups_arg,
            unmatched_methods: unmatched_methods_arg,
            generic_function: generic_function_arg,
            whole_form: whole_form_arg,
            mapped_arguments: mapped_arguments_arg,
            group_specs: &group_specs,
            arguments_lambda_list: clauses.arguments_lambda_list,
            generic_function_variable: clauses.generic_function_variable,
            body_forms: &body_forms,
        },
    )?;
    let defun = scope.intern(runtime, COMMON_LISP, "DEFUN")?;
    let mut helper_arguments = scope.root_many(&[]);
    for argument in [
        groups_arg,
        unmatched_methods_arg,
        options_arg,
        generic_function_arg,
        whole_form_arg,
        mapped_arguments_arg,
    ] {
        macro_push_handle(&mut scope, &mut helper_arguments, argument);
    }
    let helper_lambda_list = scope.make_list(runtime, &helper_arguments)?;
    let helper = make_form(
        &mut scope,
        runtime,
        &[defun, function_name, helper_lambda_list, body],
    )?;
    note_method_combination(&mut scope, runtime, name, form, None)?;
    let expansion = method_combination_definition_expansion(
        &mut scope,
        runtime,
        name,
        form,
        function_name,
        helper,
    )?;
    Ok(scope.get(expansion).as_word())
}

fn is_short_method_combination<'ctx>(
    scope: &Scope<'ctx>,
    parts: &ncl_object::HandleVec<'ctx>,
) -> bool {
    parts.as_slice().get(2).is_none_or(|part| {
        let word = scope.get(*part).as_word();
        word != Word::NIL && !word.is_cons()
    })
}

fn short_form_method_combination<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    form: ncl_object::Handle<'ctx>,
    parts: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [operator_key, identity_key, documentation_key] = intern_names(
        scope,
        runtime,
        [
            ("KEYWORD", "OPERATOR"),
            ("KEYWORD", "IDENTITY-WITH-ONE-ARGUMENT"),
            ("KEYWORD", "DOCUMENTATION"),
        ],
    )?;
    let mut operator = name;
    let mut identity = scope.root(Local::from_word(Word::NIL));
    let options = parts.as_slice().get(2..).unwrap_or_default();
    for pair in options.chunks(2) {
        let [key, value] = pair else {
            return Err(ObjectError::TypeError);
        };
        let key = scope.get(*key).as_word();
        if key == scope.get(operator_key).as_word() {
            if !matches!(
                ncl_object::classify_object(scope.context(), scope.get(*value).as_word()),
                ObjectRef::Symbol(_)
            ) {
                return Err(ObjectError::TypeError);
            }
            operator = *value;
        } else if key == scope.get(identity_key).as_word() {
            identity = *value;
        } else if key == scope.get(documentation_key).as_word() {
            if !matches!(
                ncl_object::classify_object(scope.context(), scope.get(*value).as_word()),
                ObjectRef::String(_)
            ) {
                return Err(ObjectError::TypeError);
            }
        } else {
            return Err(ObjectError::TypeError);
        }
    }
    let descriptor = make_form(scope, runtime, &[operator, identity])?;
    note_method_combination(scope, runtime, name, form, Some(descriptor))?;
    let definition = property_assignment(
        scope,
        runtime,
        name,
        METHOD_COMBINATION_DEFINITION_KEY_NAME,
        form,
    )?;
    let short = property_assignment(
        scope,
        runtime,
        name,
        SHORT_METHOD_COMBINATION_KEY_NAME,
        descriptor,
    )?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let clear_helper = property_assignment(
        scope,
        runtime,
        name,
        METHOD_COMBINATION_FUNCTION_KEY_NAME,
        nil,
    )?;
    let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
    let name = quoted(scope, runtime, name)?;
    make_form(
        scope,
        runtime,
        &[progn, definition, short, clear_helper, name],
    )
}

fn property_assignment<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    key: &str,
    value: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [setf, get] = intern_names(
        scope,
        runtime,
        [(COMMON_LISP, "SETF"), (COMMON_LISP, "GET")],
    )?;
    let name = quoted(scope, runtime, name)?;
    let key = scope.intern(runtime, "NCL", key)?;
    let key = quoted(scope, runtime, key)?;
    let place = make_form(scope, runtime, &[get, name, key])?;
    let value = quoted(scope, runtime, value)?;
    make_form(scope, runtime, &[setf, place, value])
}

fn long_form_method_combination_clauses<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parts: &ncl_object::HandleVec<'ctx>,
) -> Result<LongFormMethodCombinationClauses<'ctx>, ObjectError> {
    let [arguments_keyword, generic_function_keyword] = intern_names(
        scope,
        runtime,
        [("KEYWORD", "ARGUMENTS"), ("KEYWORD", "GENERIC-FUNCTION")],
    )?;
    let mut clauses = LongFormMethodCombinationClauses {
        arguments_lambda_list: None,
        generic_function_variable: None,
        body_start: 4,
    };
    while let Some(clause) = parts.as_slice().get(clauses.body_start).copied() {
        if !scope.get(clause).as_word().is_cons() {
            break;
        }
        let fields = macro_list_to_handles(scope, clause)?;
        let Some(option) = fields.as_slice().first().copied() else {
            break;
        };
        let option_word = scope.get(option).as_word();
        if option_word == scope.get(arguments_keyword).as_word()
            && clauses.arguments_lambda_list.is_none()
        {
            let mut lambda_list = scope.root_many(&[]);
            for argument in fields.as_slice().iter().copied().skip(1) {
                macro_push_handle(scope, &mut lambda_list, argument);
            }
            clauses.arguments_lambda_list = Some(scope.make_list(runtime, &lambda_list)?);
        } else if option_word == scope.get(generic_function_keyword).as_word()
            && clauses.generic_function_variable.is_none()
        {
            let [_, variable] = fields.as_slice() else {
                return Err(ObjectError::TypeError);
            };
            if !matches!(
                ncl_object::classify_object(scope.context(), scope.get(*variable).as_word()),
                ObjectRef::Symbol(_)
            ) {
                return Err(ObjectError::TypeError);
            }
            clauses.generic_function_variable = Some(*variable);
        } else {
            break;
        }
        clauses.body_start += 1;
    }
    Ok(clauses)
}

fn method_combination_definition_expansion<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    definition: ncl_object::Handle<'ctx>,
    function_name: ncl_object::Handle<'ctx>,
    helper: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let setf = scope.intern(runtime, COMMON_LISP, "SETF")?;
    let get = scope.intern(runtime, COMMON_LISP, "GET")?;
    let quoted_name = quoted(scope, runtime, name)?;
    let definition_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME)?;
    let quoted_definition_key = quoted(scope, runtime, definition_key)?;
    let definition_place = make_form(scope, runtime, &[get, quoted_name, quoted_definition_key])?;
    let quoted_definition = quoted(scope, runtime, definition)?;
    let store_definition = make_form(scope, runtime, &[setf, definition_place, quoted_definition])?;
    let function_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    let quoted_function_key = quoted(scope, runtime, function_key)?;
    let function_place = make_form(scope, runtime, &[get, quoted_name, quoted_function_key])?;
    let quoted_function_name = quoted(scope, runtime, function_name)?;
    let store_function = make_form(
        scope,
        runtime,
        &[setf, function_place, quoted_function_name],
    )?;
    let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
    make_form(
        scope,
        runtime,
        &[progn, helper, store_definition, store_function, quoted_name],
    )
}

fn long_form_method_combination_helper_body<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    definition: LongFormMethodCombinationDefinition<'_, 'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let LongFormMethodCombinationDefinition {
        function,
        apply,
        lambda,
        combination_lambda_list,
        options,
        groups,
        unmatched_methods,
        generic_function,
        whole_form,
        mapped_arguments,
        group_specs,
        arguments_lambda_list,
        generic_function_variable,
        body_forms,
    } = definition;
    let let_symbol = scope.intern(runtime, COMMON_LISP, "LET")?;
    let group_bindings = long_form_method_group_bindings(scope, runtime, groups, group_specs)?;
    let group_bindings = scope.make_list(runtime, &group_bindings)?;
    let mut group_body = scope.root_many(&[]);
    macro_push_handle(scope, &mut group_body, let_symbol);
    macro_push_handle(scope, &mut group_body, group_bindings);
    for form in body_forms.iter().copied() {
        macro_push_handle(scope, &mut group_body, form);
    }
    let group_body = scope.make_list(runtime, &group_body)?;
    let mut outer_bindings = scope.root_many(&[]);
    if let Some(variable) = generic_function_variable {
        let binding = make_form(scope, runtime, &[variable, generic_function])?;
        macro_push_handle(scope, &mut outer_bindings, binding);
    }
    let combination_body = if let Some(arguments_lambda_list) = arguments_lambda_list {
        let (lambda_list, whole) =
            super::lib_dispatch_custom_arguments::method_combination_argument_lambda_list(
                scope,
                runtime,
                arguments_lambda_list,
            )?;
        if let Some(variable) = whole {
            let binding = make_form(scope, runtime, &[variable, whole_form])?;
            macro_push_handle(scope, &mut outer_bindings, binding);
        }
        let argument_lambda = make_form(scope, runtime, &[lambda, lambda_list, group_body])?;
        let function_form = make_form(scope, runtime, &[function, argument_lambda])?;
        make_form(scope, runtime, &[apply, function_form, mapped_arguments])?
    } else {
        group_body
    };
    let invalid_method_check = unmatched_method_check(scope, runtime, unmatched_methods)?;
    let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
    let combination_body = make_form(
        scope,
        runtime,
        &[progn, invalid_method_check, combination_body],
    )?;
    let combination_lambda = make_form(
        scope,
        runtime,
        &[lambda, combination_lambda_list, combination_body],
    )?;
    let function_form = make_form(scope, runtime, &[function, combination_lambda])?;
    let result = make_form(scope, runtime, &[apply, function_form, options])?;
    let outer_bindings = scope.make_list(runtime, &outer_bindings)?;
    make_form(scope, runtime, &[let_symbol, outer_bindings, result])
}

fn unmatched_method_check<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    unmatched_methods: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [lambda, function, mapc, invalid_method_error] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "LAMBDA"),
            (COMMON_LISP, "FUNCTION"),
            (COMMON_LISP, "MAPC"),
            (COMMON_LISP, "INVALID-METHOD-ERROR"),
        ],
    )?;
    let method = gensym(scope, runtime)?;
    let format_control = scope.make_string(
        runtime,
        &"Applicable method is not accepted by a method group"
            .chars()
            .collect::<Vec<_>>(),
    )?;
    let invalid_call = make_form(
        scope,
        runtime,
        &[invalid_method_error, method, format_control],
    )?;
    let lambda_arguments = scope.root_many(&[Local::from_word(scope.get(method).as_word())]);
    let lambda_arguments = scope.make_list(runtime, &lambda_arguments)?;
    let method_function = make_form(scope, runtime, &[lambda, lambda_arguments, invalid_call])?;
    let method_function = make_form(scope, runtime, &[function, method_function])?;
    make_form(scope, runtime, &[mapc, method_function, unmatched_methods])
}

fn long_form_method_group_bindings<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    groups: ncl_object::Handle<'ctx>,
    specs: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let mut bindings = scope.root_many(&[]);
    for (index, specifier) in specs.iter().copied().enumerate() {
        let binding = long_form_method_group_binding(scope, runtime, groups, index, specifier)?;
        macro_push_handle(scope, &mut bindings, binding);
    }
    Ok(bindings)
}

fn long_form_method_group_binding<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    groups: ncl_object::Handle<'ctx>,
    index: usize,
    specifier: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let fields = macro_list_to_handles(scope, specifier)?;
    let variable = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
    let options = parse_method_group_options(scope, runtime, &fields)?;
    let nth = scope.intern(runtime, COMMON_LISP, "NTH")?;
    let index = scope.root(Local::from_word(Word::fixnum(
        i64::try_from(index).map_err(|_| ObjectError::Layout)?,
    )));
    let group = make_form(scope, runtime, &[nth, index, groups])?;
    let group = order_method_group(scope, runtime, group, options.order)?;
    let group = require_method_group(scope, runtime, group, options.required)?;
    make_form(scope, runtime, &[variable, group])
}

include!("lib_method_combination_groups.rs");
