fn parse_method_group_options<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    fields: &ncl_object::HandleVec<'ctx>,
) -> Result<MethodGroupOptions<'ctx>, ObjectError> {
    let [order_keyword, required_keyword, description_keyword] = intern_names(
        scope,
        runtime,
        [
            ("KEYWORD", "ORDER"),
            ("KEYWORD", "REQUIRED"),
            ("KEYWORD", "DESCRIPTION"),
        ],
    )?;
    let mut options = MethodGroupOptions {
        order: None,
        required: None,
    };
    let mut option_index = 1;
    let mut options_started = false;
    while let Some(&key) = fields.as_slice().get(option_index) {
        let key_word = scope.get(key).as_word();
        let is_option = [order_keyword, required_keyword, description_keyword]
            .iter()
            .any(|option| scope.get(*option).as_word() == key_word);
        if !is_option {
            if options_started {
                return Err(ObjectError::TypeError);
            }
            option_index += 1;
            continue;
        }
        options_started = true;
        let value = *fields
            .as_slice()
            .get(option_index + 1)
            .ok_or(ObjectError::TypeError)?;
        if key_word == scope.get(order_keyword).as_word() {
            if options.order.replace(value).is_some() {
                return Err(ObjectError::TypeError);
            }
        } else if key_word == scope.get(required_keyword).as_word()
            && options.required.replace(value).is_some()
        {
            return Err(ObjectError::TypeError);
        }
        option_index += 2;
    }
    Ok(options)
}

fn order_method_group<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    group: ncl_object::Handle<'ctx>,
    order: Option<ncl_object::Handle<'ctx>>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let Some(order_form) = order else {
        return Ok(group);
    };
    let [
        let_symbol,
        if_symbol,
        eq_symbol,
        reverse,
        error,
        first,
        last,
    ] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "LET"),
            (COMMON_LISP, "IF"),
            (COMMON_LISP, "EQ"),
            (COMMON_LISP, "REVERSE"),
            (COMMON_LISP, "ERROR"),
            ("KEYWORD", "MOST-SPECIFIC-FIRST"),
            ("KEYWORD", "MOST-SPECIFIC-LAST"),
        ],
    )?;
    let variable = gensym(scope, runtime)?;
    let first_condition = make_form(scope, runtime, &[eq_symbol, variable, first])?;
    let last_condition = make_form(scope, runtime, &[eq_symbol, variable, last])?;
    let reversed_group = make_form(scope, runtime, &[reverse, group])?;
    let message = scope.make_string(
        runtime,
        &"Invalid method group order".chars().collect::<Vec<_>>(),
    )?;
    let error_form = make_form(scope, runtime, &[error, message])?;
    let last_branch = make_form(
        scope,
        runtime,
        &[if_symbol, last_condition, reversed_group, error_form],
    )?;
    let selected_group = make_form(
        scope,
        runtime,
        &[if_symbol, first_condition, group, last_branch],
    )?;
    let binding = make_form(scope, runtime, &[variable, order_form])?;
    let mut bindings = scope.root_many(&[]);
    macro_push_handle(scope, &mut bindings, binding);
    let bindings = scope.make_list(runtime, &bindings)?;
    make_form(scope, runtime, &[let_symbol, bindings, selected_group])
}

fn require_method_group<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    group: ncl_object::Handle<'ctx>,
    required: Option<ncl_object::Handle<'ctx>>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let Some(required_form) = required else {
        return Ok(group);
    };
    let [let_symbol, if_symbol, error] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "LET"),
            (COMMON_LISP, "IF"),
            (COMMON_LISP, "ERROR"),
        ],
    )?;
    let variable = gensym(scope, runtime)?;
    let message = scope.make_string(
        runtime,
        &"Required method group is empty".chars().collect::<Vec<_>>(),
    )?;
    let error_form = make_form(scope, runtime, &[error, message])?;
    let present_branch = make_form(scope, runtime, &[if_symbol, variable, variable, error_form])?;
    let selected_group = make_form(
        scope,
        runtime,
        &[if_symbol, required_form, present_branch, variable],
    )?;
    let binding = make_form(scope, runtime, &[variable, group])?;
    let mut bindings = scope.root_many(&[]);
    macro_push_handle(scope, &mut bindings, binding);
    let bindings = scope.make_list(runtime, &bindings)?;
    make_form(scope, runtime, &[let_symbol, bindings, selected_group])
}

/// CLHS DEFINE-METHOD-COMBINATION: the DEFGENERIC forms after a top level
/// definition recognize its name before the definition is evaluated. A name that
/// has a definition keeps it until then.
fn note_method_combination<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    definition: ncl_object::Handle<'ctx>,
    short_descriptor: Option<ncl_object::Handle<'ctx>>,
) -> Result<(), ObjectError> {
    let [definition_key, short_key] = intern_names(
        scope,
        runtime,
        [
            ("NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME),
            ("NCL", SHORT_METHOD_COMBINATION_KEY_NAME),
        ],
    )?;
    if symbol_plist_property(scope, name, definition_key)?.is_some() {
        return Ok(());
    }
    if let Some(descriptor) = short_descriptor {
        set_symbol_plist_property(scope, runtime, name, short_key, descriptor)?;
    }
    set_symbol_plist_property(scope, runtime, name, definition_key, definition)
}
