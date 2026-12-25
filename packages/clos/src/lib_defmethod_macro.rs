fn define_method_combination_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    lib_method_combination_macro::define_method_combination_macro_builtin(
        ctx, runtime, args, values,
    )
}

static METHOD_FUNCTION_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn defmethod_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let form = scope.root(ncl_object::Local::from_word(args.required(0)?));
    let expansion = defmethod_macro_expansion(&mut scope, runtime, form, false)?;
    Ok(scope.get(expansion).as_word())
}

#[expect(
    clippy::too_many_lines,
    reason = "The method expansion preserves qualifiers, specializers, and body order in one pass."
)]
fn defmethod_macro_expansion<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
    is_defgeneric_method: bool,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let parts = macro_list_to_handles(scope, form)?;
    let written_name = *parts.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let setf_generic = setf_generic_name(scope, runtime, written_name)?;
    let (name, block_name) = setf_generic
        .as_ref()
        .map_or((written_name, written_name), |setf_name| {
            (setf_name.proxy, setf_name.base)
        });
    let mut specializer_index = 2;
    let mut qualifier_handles = scope.root_many(&[]);
    while let Some(value) = parts.as_slice().get(specializer_index).copied() {
        if scope.get(value).as_word() == Word::NIL || scope.get(value).as_word().is_cons() {
            break;
        }
        macro_push_handle(scope, &mut qualifier_handles, value);
        specializer_index += 1;
    }
    let qualifier = match qualifier_handles.as_slice().first() {
        Some(value) => scope.root(ncl_object::Local::from_word(scope.get(*value).as_word())),
        None => scope.root(ncl_object::Local::from_word(Word::NIL)),
    };
    let qualifier_list = scope.make_list(runtime, &qualifier_handles)?;
    let specializer_form = *parts
        .as_slice()
        .get(specializer_index)
        .ok_or(ObjectError::TypeError)?;
    let specializer_fields = macro_list_to_handles(scope, specializer_form)?;
    let [rest, optional, key, allow_other_keys, aux] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "&REST"),
            (COMMON_LISP, "&OPTIONAL"),
            (COMMON_LISP, "&KEY"),
            (COMMON_LISP, "&ALLOW-OTHER-KEYS"),
            (COMMON_LISP, "&AUX"),
        ],
    )?;
    let mut user_lambda = scope.root_many(&[]);
    let mut dispatch_specializers = scope.root_many(&[]);
    let mut lambda_list_started = false;
    for field in specializer_fields.iter().copied() {
        let field_word = scope.get(field).as_word();
        if lambda_list_started {
            macro_push_handle(scope, &mut user_lambda, field);
        } else if field_word == scope.get(optional).as_word()
            || field_word == scope.get(rest).as_word()
            || field_word == scope.get(key).as_word()
            || field_word == scope.get(allow_other_keys).as_word()
            || field_word == scope.get(aux).as_word()
        {
            macro_push_handle(scope, &mut user_lambda, field);
            lambda_list_started = true;
        } else if field_word.is_cons() {
            let fields = macro_list_to_handles(scope, field)?;
            let parameter = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
            macro_push_handle(scope, &mut user_lambda, parameter);
            macro_push_handle(scope, &mut dispatch_specializers, field);
        } else {
            macro_push_handle(scope, &mut user_lambda, field);
            let t = scope.intern(runtime, COMMON_LISP, "T")?;
            let mut specializer = scope.root_many(&[]);
            macro_push_handle(scope, &mut specializer, field);
            macro_push_handle(scope, &mut specializer, t);
            let specializer = scope.make_list(runtime, &specializer)?;
            macro_push_handle(scope, &mut dispatch_specializers, specializer);
        }
    }
    let [
        defun,
        dispatch,
        args_symbol,
        function_operator,
        tag,
        add_method,
        block,
        progn,
        list,
    ] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "DEFUN"),
            (COMMON_LISP, "%CLOS-DISPATCH"),
            (COMMON_LISP, "ARGS"),
            (COMMON_LISP, "FUNCTION"),
            ("NCL", "*CLOS-METHOD-DEFINITION*"),
            (COMMON_LISP, "%CLOS-ADD-METHOD"),
            (COMMON_LISP, "BLOCK"),
            (COMMON_LISP, "PROGN"),
            (COMMON_LISP, "LIST"),
        ],
    )?;
    let dispatch_specializers = specializers_form(scope, runtime, list, &dispatch_specializers)?;
    let body_start = specializer_index + 1;
    let body_forms = scope.root_many(
        &parts
            .as_slice()
            .iter()
            .skip(body_start)
            .map(|handle| ncl_object::Local::from_word(scope.get(*handle).as_word()))
            .collect::<Vec<_>>(),
    );
    let method_name = {
        let id = METHOD_FUNCTION_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        scope.intern(runtime, "NCL", &format!("%CLOS-METHOD-{id}"))?
    };
    let method_function = make_form(scope, runtime, &[function_operator, method_name])?;
    let origin = scope.root(ncl_object::Local::from_word(if is_defgeneric_method {
        Word::fixnum(1)
    } else {
        Word::NIL
    }));
    let mut definition = scope.root_many(&[]);
    macro_push_handle(scope, &mut definition, list);
    let constants = [tag, qualifier, qualifier_list];
    for constant in constants {
        let constant = quoted(scope, runtime, constant)?;
        macro_push_handle(scope, &mut definition, constant);
    }
    macro_push_handle(scope, &mut definition, dispatch_specializers);
    macro_push_handle(scope, &mut definition, origin);
    let written_lambda_list = scope.make_list(runtime, &user_lambda)?;
    let written_lambda_list = quoted(scope, runtime, written_lambda_list)?;
    macro_push_handle(scope, &mut definition, written_lambda_list);
    let definition = scope.make_list(runtime, &definition)?;
    let quoted_name = quoted(scope, runtime, name)?;
    let registration = make_form(
        scope,
        runtime,
        &[
            add_method,
            quoted_name,
            definition,
            method_function,
        ],
    )?;
    let next_methods = gensym(scope, runtime)?;
    let current_arguments = gensym(scope, runtime)?;
    let prefix_length = method_body_prefix_length(scope, runtime, &body_forms)?;
    let block_forms = scope.root_many(
        &body_forms
            .iter()
            .skip(prefix_length)
            .map(|handle| ncl_object::Local::from_word(scope.get(*handle).as_word()))
            .collect::<Vec<_>>(),
    );
    let progn_body = rewrite_method_body(
        scope,
        runtime,
        &block_forms,
        next_methods,
        current_arguments,
    )?;
    let method_block = make_form(scope, runtime, &[block, block_name, progn_body])?;
    let method_parameters = method_parameters_allowing_keys(scope, runtime, &user_lambda)?;
    let method_lambda_list = method_lambda_list(
        scope,
        runtime,
        next_methods,
        current_arguments,
        &method_parameters,
    )?;
    let mut method_definition = scope.root_many(&[]);
    macro_push_handle(scope, &mut method_definition, defun);
    macro_push_handle(scope, &mut method_definition, method_name);
    macro_push_handle(scope, &mut method_definition, method_lambda_list);
    for declaration in body_forms.iter().take(prefix_length).copied() {
        macro_push_handle(scope, &mut method_definition, declaration);
    }
    macro_push_handle(scope, &mut method_definition, method_block);
    let method_definition = scope.make_list(runtime, &method_definition)?;
    let dispatch_call = make_form(scope, runtime, &[dispatch, quoted_name, args_symbol])?;
    let wrapper_lambda = make_form(scope, runtime, &[rest, args_symbol])?;
    let wrapper = make_form(
        scope,
        runtime,
        &[defun, name, wrapper_lambda, dispatch_call],
    )?;
    let initialization_base = initialization_base(scope, runtime, name, quoted_name)?;
    let generic_initialization = if is_defgeneric_method || initialization_base.is_some() {
        None
    } else {
        let generic_lambda_list = implicit_generic_lambda_list(scope, runtime, &user_lambda)?;
        let (_, _, ensure_generic) = defgeneric_setup(scope, runtime, name, generic_lambda_list)?;
        let setf = scope.intern(runtime, COMMON_LISP, "SETF")?;
        let get = scope.intern(runtime, COMMON_LISP, "GET")?;
        let lambda_list_key =
            scope.intern(runtime, "NCL", GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME)?;
        let quoted_lambda_list_key = quoted(scope, runtime, lambda_list_key)?;
        let lambda_list_place =
            make_form(scope, runtime, &[get, quoted_name, quoted_lambda_list_key])?;
        let quoted_generic_lambda_list = quoted(scope, runtime, generic_lambda_list)?;
        let store_generic_lambda_list = make_form(
            scope,
            runtime,
            &[setf, lambda_list_place, quoted_generic_lambda_list],
        )?;
        let initialize_generic = make_form(
            scope,
            runtime,
            &[progn, ensure_generic, store_generic_lambda_list],
        )?;
        let registered =
            scope.intern(runtime, COMMON_LISP, "%CLOS-GENERIC-FUNCTION-REGISTERED-P")?;
        let if_symbol = scope.intern(runtime, COMMON_LISP, "IF")?;
        let is_registered = make_form(scope, runtime, &[registered, quoted_name])?;
        let nil = scope.root(ncl_object::Local::from_word(Word::NIL));
        Some(make_form(
            scope,
            runtime,
            &[if_symbol, is_registered, nil, initialize_generic],
        )?)
    };
    let wrapper_form = if is_defgeneric_method {
        None
    } else {
        let registered =
            scope.intern(runtime, COMMON_LISP, "%CLOS-GENERIC-FUNCTION-REGISTERED-P")?;
        let if_symbol = scope.intern(runtime, COMMON_LISP, "IF")?;
        let is_registered = make_form(scope, runtime, &[registered, quoted_name])?;
        let nil = scope.root(ncl_object::Local::from_word(Word::NIL));
        let setup = if let Some(base) = initialization_base {
            make_form(scope, runtime, &[progn, base, wrapper])?
        } else {
            wrapper
        };
        let condition = make_form(scope, runtime, &[if_symbol, is_registered, nil, setup])?;
        Some(condition)
    };
    let mut result = scope.root_many(&[]);
    macro_push_handle(scope, &mut result, progn);
    if let Some(generic_initialization) = generic_initialization {
        macro_push_handle(scope, &mut result, generic_initialization);
    }
    if let Some(wrapper) = wrapper_form {
        macro_push_handle(scope, &mut result, wrapper);
    }
    if setf_generic.is_some() {
        let alias = setf_generic_alias(scope, runtime, written_name, name)?;
        macro_push_handle(scope, &mut result, alias);
    }
    macro_push_handle(scope, &mut result, method_definition);
    macro_push_handle(scope, &mut result, registration);
    scope.make_list(runtime, &result)
}

/// Counts the leading declarations and docstring that `DEFUN` keeps outside its block.
fn method_body_prefix_length<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    forms: &ncl_object::HandleVec<'ctx>,
) -> Result<usize, ObjectError> {
    let declare = scope.intern(runtime, COMMON_LISP, "DECLARE")?;
    let mut elements = Vec::with_capacity(forms.len());
    for form in forms.iter().copied() {
        let word = scope.get(form).as_word();
        let element = if word.is_cons()
            && ncl_object::car(scope.context_mut(), word)? == scope.get(declare).as_word()
        {
            LambdaBodyElement::Declaration
        } else if matches!(
            ncl_object::classify_object(scope.context(), word),
            ncl_object::ObjectRef::String(_)
        ) {
            LambdaBodyElement::String
        } else {
            LambdaBodyElement::Form
        };
        elements.push(element);
    }
    Ok(split_lambda_body_prefix(&elements).len())
}

fn gensym<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let package = runtime.ensure_package(scope.context_mut(), "NCL")?;
    let symbol = ncl_object::Package::from_word(package).gensym(scope.context_mut(), runtime)?;
    Ok(scope.root(ncl_object::Local::from_word(symbol)))
}

fn initialization_base<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    quoted_name: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    if !is_initialization_base_name(scope, runtime, name)? {
        return Ok(None);
    }
    let ensure = scope.intern(runtime, COMMON_LISP, "%CLOS-ENSURE-INITIALIZATION-BASE")?;
    Ok(Some(make_form(scope, runtime, &[ensure, quoted_name])?))
}

fn method_lambda_list<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    next_methods: ncl_object::Handle<'ctx>,
    current_arguments: ncl_object::Handle<'ctx>,
    user_args: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut values = scope.root_many(&[]);
    macro_push_handle(scope, &mut values, next_methods);
    macro_push_handle(scope, &mut values, current_arguments);
    for value in user_args.iter().copied() {
        macro_push_handle(scope, &mut values, value);
    }
    scope.make_list(runtime, &values)
}

struct MethodRewrite<'ctx> {
    next_methods: ncl_object::Handle<'ctx>,
    current_arguments: ncl_object::Handle<'ctx>,
    call_next_name: ncl_object::Handle<'ctx>,
    call_next_user_name: ncl_object::Handle<'ctx>,
    next_method_p_name: ncl_object::Handle<'ctx>,
    next_method_p_user_name: ncl_object::Handle<'ctx>,
    list_name: ncl_object::Handle<'ctx>,
    call_next: ncl_object::Handle<'ctx>,
    next_method_p: ncl_object::Handle<'ctx>,
    quote_name: ncl_object::Handle<'ctx>,
    defun_name: ncl_object::Handle<'ctx>,
    lambda_name: ncl_object::Handle<'ctx>,
}

fn rewrite_method_body<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    forms: &ncl_object::HandleVec<'ctx>,
    next_methods: ncl_object::Handle<'ctx>,
    current_arguments: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let rewrite = MethodRewrite {
        next_methods,
        current_arguments,
        call_next_name: scope.intern(runtime, "COMMON-LISP-USER", "CALL-NEXT-METHOD")?,
        call_next_user_name: scope.intern(runtime, COMMON_LISP, "CALL-NEXT-METHOD")?,
        next_method_p_name: scope.intern(runtime, "COMMON-LISP-USER", "NEXT-METHOD-P")?,
        next_method_p_user_name: scope.intern(runtime, COMMON_LISP, "NEXT-METHOD-P")?,
        list_name: scope.intern(runtime, COMMON_LISP, "LIST")?,
        call_next: scope.intern(runtime, COMMON_LISP, "%CLOS-CALL-NEXT-METHOD")?,
        next_method_p: scope.intern(runtime, COMMON_LISP, "%CLOS-NEXT-METHOD-P")?,
        quote_name: scope.intern(runtime, COMMON_LISP, "QUOTE")?,
        defun_name: scope.intern(runtime, COMMON_LISP, "DEFUN")?,
        lambda_name: scope.intern(runtime, COMMON_LISP, "LAMBDA")?,
    };
    let mut rewritten = scope.root_many(&[]);
    for form in forms.iter().copied() {
        let value = rewrite_method_form(scope, runtime, form, &rewrite)?;
        macro_push_handle(scope, &mut rewritten, value);
    }
    make_progn(scope, runtime, &rewritten)
}

fn rewrite_method_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
    rewrite: &MethodRewrite<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    if !scope.get(form).as_word().is_cons() {
        return Ok(form);
    }
    let fields = macro_list_to_handles(scope, form);
    if matches!(&fields, Err(ObjectError::TypeError)) {
        return Ok(form);
    }
    let fields = fields?;
    let operator = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
    let operator_word = scope.get(operator).as_word();
    if operator_word == scope.get(rewrite.quote_name).as_word()
        || operator_word == scope.get(rewrite.defun_name).as_word()
    {
        return Ok(form);
    }
    if operator_word == scope.get(rewrite.lambda_name).as_word() {
        // The lambda list binds names; only the body can call the next method.
        let mut rewritten = scope.root_many(&[]);
        for (index, field) in fields.iter().copied().enumerate() {
            let value = if index < 2 {
                field
            } else {
                rewrite_method_form(scope, runtime, field, rewrite)?
            };
            macro_push_handle(scope, &mut rewritten, value);
        }
        return scope.make_list(runtime, &rewritten);
    }
    if fields.len() == 2
        && let Some(function) = next_method_function(scope, runtime, &fields, rewrite)?
    {
        return Ok(function);
    }
    if operator_word == scope.get(rewrite.call_next_name).as_word()
        || operator_word == scope.get(rewrite.call_next_user_name).as_word()
    {
        if fields.len() == 1 {
            return make_form(
                scope,
                runtime,
                &[
                    rewrite.call_next,
                    rewrite.next_methods,
                    rewrite.current_arguments,
                ],
            );
        }
        let mut supplied = scope.root_many(&[]);
        for value in fields.as_slice().iter().skip(1).copied() {
            let rewritten = rewrite_method_form(scope, runtime, value, rewrite)?;
            macro_push_handle(scope, &mut supplied, rewritten);
        }
        let mut supplied_form = scope.root_many(&[]);
        macro_push_handle(scope, &mut supplied_form, rewrite.list_name);
        for value in supplied.iter().copied() {
            macro_push_handle(scope, &mut supplied_form, value);
        }
        let supplied = scope.make_list(runtime, &supplied_form)?;
        return make_form(
            scope,
            runtime,
            &[
                rewrite.call_next,
                rewrite.next_methods,
                supplied,
                rewrite.current_arguments,
            ],
        );
    }
    if operator_word == scope.get(rewrite.next_method_p_name).as_word()
        || operator_word == scope.get(rewrite.next_method_p_user_name).as_word()
    {
        // The builtin rejects the arguments that NEXT-METHOD-P does not take.
        let mut call = vec![rewrite.next_method_p, rewrite.next_methods];
        for value in fields.as_slice().iter().skip(1).copied() {
            call.push(rewrite_method_form(scope, runtime, value, rewrite)?);
        }
        return make_form(scope, runtime, &call);
    }
    let mut rewritten = scope.root_many(&[]);
    for field in fields.iter().copied() {
        let value = rewrite_method_form(scope, runtime, field, rewrite)?;
        macro_push_handle(scope, &mut rewritten, value);
    }
    scope.make_list(runtime, &rewritten)
}
