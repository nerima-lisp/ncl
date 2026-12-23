use super::*;

fn expansion_contains_symbol(
    scope: &mut Scope<'_>,
    form: Word,
    name: &str,
) -> Result<bool, ObjectError> {
    if matches!(
        ncl_object::classify_object(scope.context(), form),
        ObjectRef::Symbol(_)
    ) && symbol_name_string(scope.context(), form)? == name
    {
        return Ok(true);
    }
    if !form.is_cons() {
        return Ok(false);
    }
    let fields = list_words(scope, form)?;
    for field in fields {
        if expansion_contains_symbol(scope, field, name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[test]
fn long_form_group_order_and_required_options_expand_inside_the_combination_scope()
-> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let (form, lambda_list_word) = weighted_method_combination_form(&mut scope, &runtime)?;
    let mut form_word = scope.get(form).as_word();
    let _form_root = ncl_object::push_heap_root(&runtime, &mut form_word);
    drop(scope);

    let input = [form_word];
    let args = BuiltinArgs::new(&input);
    let mut values = MultipleValues::new();
    let mut expansion_word =
        crate::define_method_combination_macro_builtin(&mut context, &runtime, &args, &mut values)?;
    let _expansion_root = ncl_object::push_heap_root(&runtime, &mut expansion_word);
    let mut scope = Scope::new(&mut context);
    assert_long_form_helper_parameters(&mut scope, expansion_word, lambda_list_word)?;
    assert_long_form_argument_mapping(&mut scope, expansion_word)?;
    Ok(())
}

fn weighted_method_combination_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<(ncl_object::Handle<'ctx, Word>, Word), ObjectError> {
    let define = scope.intern(runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(runtime, "NCL", "WEIGHTED-PROBE")?;
    let groups = weighted_method_group_specs(scope, runtime)?;
    let arguments = weighted_method_combination_arguments(scope, runtime)?;
    let form_fields = [
        scope.get(define).as_word(),
        scope.get(name).as_word(),
        scope.get(arguments.lambda_list).as_word(),
        scope.get(groups).as_word(),
        scope.get(arguments.arguments_clause).as_word(),
        scope.get(arguments.generic_function_clause).as_word(),
        scope.get(arguments.whole).as_word(),
    ];
    let form = make_list(scope, runtime, &form_fields)?;
    Ok((form, scope.get(arguments.lambda_list).as_word()))
}

struct WeightedMethodCombinationArguments<'ctx> {
    lambda_list: ncl_object::Handle<'ctx, Word>,
    arguments_clause: ncl_object::Handle<'ctx, Word>,
    generic_function_clause: ncl_object::Handle<'ctx, Word>,
    whole: ncl_object::Handle<'ctx, Word>,
}

fn weighted_method_group_specs<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx, Word>, ObjectError> {
    let positive_group = scope.intern(runtime, "NCL", "POSITIVE-METHODS")?;
    let zero_group = scope.intern(runtime, "NCL", "ZERO-METHODS")?;
    let qualifier = scope.intern(runtime, "KEYWORD", "POSITIVE")?;
    let zero_qualifier = scope.intern(runtime, "KEYWORD", "ZERO")?;
    let alternate_qualifier = scope.intern(runtime, "KEYWORD", "ZERO-ALTERNATE")?;
    let order = scope.intern(runtime, "NCL", "ORDER")?;
    let required = scope.intern(runtime, "NCL", "REQUIRED")?;
    let order_key = scope.intern(runtime, "KEYWORD", "ORDER")?;
    let required_key = scope.intern(runtime, "KEYWORD", "REQUIRED")?;
    let description_key = scope.intern(runtime, "KEYWORD", "DESCRIPTION")?;
    let positive_group_word = scope.get(positive_group).as_word();
    let zero_group_word = scope.get(zero_group).as_word();
    let qualifier_word = scope.get(qualifier).as_word();
    let zero_qualifier_word = scope.get(zero_qualifier).as_word();
    let alternate_qualifier_word = scope.get(alternate_qualifier).as_word();
    let order_key_word = scope.get(order_key).as_word();
    let order_word = scope.get(order).as_word();
    let required_key_word = scope.get(required_key).as_word();
    let required_word = scope.get(required).as_word();
    let description_key_word = scope.get(description_key).as_word();
    let description =
        scope.make_string(runtime, &"positive methods".chars().collect::<Vec<_>>())?;
    let description_word = scope.get(description).as_word();
    let positive_spec = make_list(
        scope,
        runtime,
        &[
            positive_group_word,
            qualifier_word,
            order_key_word,
            order_word,
            required_key_word,
            required_word,
            description_key_word,
            description_word,
        ],
    )?;
    let alternate_pattern = make_list(scope, runtime, &[alternate_qualifier_word])?;
    let alternate_pattern_word = scope.get(alternate_pattern).as_word();
    let zero_spec = make_list(
        scope,
        runtime,
        &[zero_group_word, zero_qualifier_word, alternate_pattern_word],
    )?;
    let positive_spec_word = scope.get(positive_spec).as_word();
    let zero_spec_word = scope.get(zero_spec).as_word();
    make_list(scope, runtime, &[positive_spec_word, zero_spec_word])
}

fn weighted_method_combination_arguments<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<WeightedMethodCombinationArguments<'ctx>, ObjectError> {
    let argument = scope.intern(runtime, "NCL", "ARGUMENT")?;
    let optional_argument = scope.intern(runtime, "NCL", "OPTIONAL-ARGUMENT")?;
    let rest_arguments = scope.intern(runtime, "NCL", "REST-ARGUMENTS")?;
    let key_argument = scope.intern(runtime, "NCL", "KEY-ARGUMENT")?;
    let auxiliary_argument = scope.intern(runtime, "NCL", "AUXILIARY-ARGUMENT")?;
    let order = scope.intern(runtime, "NCL", "ORDER")?;
    let required = scope.intern(runtime, "NCL", "REQUIRED")?;
    let whole = scope.intern(runtime, "NCL", "WHOLE-ARGUMENTS")?;
    let generic_function = scope.intern(runtime, "NCL", "GENERIC-FUNCTION-VARIABLE")?;
    let arguments_key = scope.intern(runtime, "KEYWORD", "ARGUMENTS")?;
    let generic_function_key = scope.intern(runtime, "KEYWORD", "GENERIC-FUNCTION")?;
    let whole_marker = scope.intern(runtime, COMMON_LISP, "&WHOLE")?;
    let optional_marker = scope.intern(runtime, COMMON_LISP, "&OPTIONAL")?;
    let rest_marker = scope.intern(runtime, COMMON_LISP, "&REST")?;
    let key_marker = scope.intern(runtime, COMMON_LISP, "&KEY")?;
    let auxiliary_marker = scope.intern(runtime, COMMON_LISP, "&AUX")?;
    let lambda_list_fields = [
        scope.get(argument).as_word(),
        scope.get(order).as_word(),
        scope.get(required).as_word(),
    ];
    let lambda_list = make_list(scope, runtime, &lambda_list_fields)?;
    let arguments_fields = [
        scope.get(arguments_key).as_word(),
        scope.get(whole_marker).as_word(),
        scope.get(whole).as_word(),
        scope.get(argument).as_word(),
        scope.get(optional_marker).as_word(),
        scope.get(optional_argument).as_word(),
        scope.get(rest_marker).as_word(),
        scope.get(rest_arguments).as_word(),
        scope.get(key_marker).as_word(),
        scope.get(key_argument).as_word(),
        scope.get(auxiliary_marker).as_word(),
        scope.get(auxiliary_argument).as_word(),
    ];
    let arguments_clause = make_list(scope, runtime, &arguments_fields)?;
    let generic_function_fields = [
        scope.get(generic_function_key).as_word(),
        scope.get(generic_function).as_word(),
    ];
    let generic_function_clause = make_list(scope, runtime, &generic_function_fields)?;
    Ok(WeightedMethodCombinationArguments {
        lambda_list,
        arguments_clause,
        generic_function_clause,
        whole,
    })
}

fn assert_long_form_helper_parameters(
    scope: &mut Scope<'_>,
    expansion_word: Word,
    lambda_list_word: Word,
) -> Result<(), ObjectError> {
    let expansion = list_words(scope, expansion_word)?;
    assert_eq!(symbol_name_string(scope.context(), expansion[0])?, "PROGN");
    let helper = list_words(scope, expansion[1])?;
    let helper_arguments = list_words(scope, helper[2])?;
    assert_eq!(helper_arguments.len(), 6);
    assert!(matches!(
        classify_object(scope.context(), helper_arguments[1]),
        ObjectRef::Symbol(_)
    ));
    for (index, expected) in [
        (0, "GROUPS"),
        (2, "OPTIONS"),
        (3, "GENERIC-FUNCTION"),
        (4, "WHOLE-FORM"),
        (5, "MAPPED-ARGUMENTS"),
    ] {
        assert_eq!(
            symbol_name_string(scope.context(), helper_arguments[index])?,
            expected
        );
    }
    let helper_body = list_words(scope, helper[3])?;
    let options_apply = list_words(scope, helper_body[2])?;
    assert_eq!(
        symbol_name_string(scope.context(), options_apply[0])?,
        "APPLY"
    );
    let option_function = list_words(scope, options_apply[1])?;
    let option_lambda = list_words(scope, option_function[1])?;
    assert_eq!(
        symbol_name_string(scope.context(), option_lambda[0])?,
        "LAMBDA"
    );
    assert_eq!(option_lambda[1], lambda_list_word);
    Ok(())
}

fn assert_long_form_argument_mapping(
    scope: &mut Scope<'_>,
    expansion_word: Word,
) -> Result<(), ObjectError> {
    let expansion = list_words(scope, expansion_word)?;
    let helper = list_words(scope, expansion[1])?;
    let helper_body = list_words(scope, helper[3])?;
    let options_apply = list_words(scope, helper_body[2])?;
    let option_function = list_words(scope, options_apply[1])?;
    let option_lambda = list_words(scope, option_function[1])?;
    let combination_body = list_words(scope, option_lambda[2])?;
    assert_eq!(
        symbol_name_string(scope.context(), combination_body[0])?,
        "PROGN"
    );
    let invalid_method_check = list_words(scope, combination_body[1])?;
    assert_eq!(
        symbol_name_string(scope.context(), invalid_method_check[0])?,
        "MAPC"
    );
    let mapc_function = list_words(scope, invalid_method_check[1])?;
    assert_eq!(
        symbol_name_string(scope.context(), mapc_function[0])?,
        "FUNCTION"
    );
    let method_lambda = list_words(scope, mapc_function[1])?;
    assert_eq!(
        symbol_name_string(scope.context(), method_lambda[0])?,
        "LAMBDA"
    );
    let invalid_method_call = list_words(scope, method_lambda[2])?;
    assert_eq!(
        symbol_name_string(scope.context(), invalid_method_call[0])?,
        "INVALID-METHOD-ERROR"
    );
    let arguments_apply = list_words(
        scope,
        *combination_body.last().ok_or(ObjectError::TypeError)?,
    )?;
    assert_eq!(
        symbol_name_string(scope.context(), arguments_apply[0])?,
        "APPLY"
    );
    let arguments_function = list_words(scope, arguments_apply[1])?;
    let arguments_lambda = list_words(scope, arguments_function[1])?;
    let mapped_lambda_list = list_words(scope, arguments_lambda[1])?;
    let mapped_lambda_names = mapped_lambda_list
        .iter()
        .map(|word| symbol_name_string(scope.context(), *word))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        mapped_lambda_names,
        [
            "ARGUMENT",
            "&OPTIONAL",
            "OPTIONAL-ARGUMENT",
            "REST-ARGUMENTS",
            "&KEY",
            "KEY-ARGUMENT",
            "&ALLOW-OTHER-KEYS",
            "&AUX",
            "AUXILIARY-ARGUMENT",
        ]
    );
    for name in ["REVERSE", "ERROR", "ORDER", "REQUIRED", "MAPPED-ARGUMENTS"] {
        assert!(expansion_contains_symbol(scope, option_lambda[2], name)?);
    }
    for name in ["WHOLE-ARGUMENTS", "GENERIC-FUNCTION-VARIABLE"] {
        assert!(expansion_contains_symbol(scope, expansion_word, name)?);
    }
    assert_eq!(expansion.len(), 5);
    Ok(())
}

#[test]
fn long_form_definition_accepts_no_body_forms() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(&runtime, "NCL", "EMPTY-BODY-COMBINATION")?;
    let define_word = scope.get(define).as_word();
    let name_word = scope.get(name).as_word();
    let form = make_list(
        &mut scope,
        &runtime,
        &[define_word, name_word, Word::NIL, Word::NIL],
    )?;
    let mut form_word = scope.get(form).as_word();
    let _form_root = ncl_object::push_heap_root(&runtime, &mut form_word);
    drop(scope);

    let input = [form_word];
    let args = BuiltinArgs::new(&input);
    let mut values = MultipleValues::new();
    let mut expansion_word =
        crate::define_method_combination_macro_builtin(&mut context, &runtime, &args, &mut values)?;
    let _expansion_root = ncl_object::push_heap_root(&runtime, &mut expansion_word);
    let mut scope = Scope::new(&mut context);
    let expansion = list_words(&mut scope, expansion_word)?;
    let helper = list_words(&mut scope, expansion[1])?;
    assert_eq!(symbol_name_string(scope.context(), helper[0])?, "DEFUN");
    Ok(())
}

fn long_form_definition<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
    groups: Word,
    clauses: &[Word],
) -> Result<ncl_object::Handle<'ctx, Word>, ObjectError> {
    let define = scope.intern(runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(runtime, "NCL", name)?;
    let mut fields = vec![
        scope.get(define).as_word(),
        scope.get(name).as_word(),
        Word::NIL,
        groups,
    ];
    fields.extend_from_slice(clauses);
    make_list(scope, runtime, &fields)
}

fn assert_long_form_type_error(runtime: &Runtime, context: &mut ThreadContext, form: Word) {
    let mut form_word = form;
    let _form_root = ncl_object::push_heap_root(runtime, &mut form_word);
    let input = [form_word];
    let args = BuiltinArgs::new(&input);
    let mut values = MultipleValues::new();
    let result =
        crate::define_method_combination_macro_builtin(context, runtime, &args, &mut values);
    assert!(matches!(result, Err(ObjectError::TypeError)));
}

const HEAP_PRESSURE_ROOTS: usize = 1_024;

fn expand_long_form_with_heap_pressure(released_cells: usize) -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let form = long_form_definition(&mut scope, &runtime, "CAPACITY-PROBE", Word::NIL, &[])?;
    let mut roots = vec![Word::NIL; HEAP_PRESSURE_ROOTS];
    roots[0] = scope.get(form).as_word();
    drop(scope);

    ncl_object::with_rooted_slice(&mut context, &roots, |context, roots| {
        let mut next_root = 1;
        for words in [65_536, 4_096, 256, 16, 1] {
            loop {
                if next_root == roots.len() {
                    return Err(ObjectError::Layout);
                }
                match ncl_object::allocate(context, &runtime, 0x7f, words) {
                    Ok(value) => {
                        roots[next_root].set(value);
                        next_root += 1;
                    }
                    Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        let end = 1 + released_cells.min(next_root - 1);
        for root in &roots[1..end] {
            root.set(Word::NIL);
        }
        context.collect(true)?;

        let words = [roots[0].get()];
        let args = BuiltinArgs::new(&words);
        let mut values = MultipleValues::new();
        let mut expansion =
            crate::define_method_combination_macro_builtin(context, &runtime, &args, &mut values)?;
        let _expansion_root = ncl_object::push_heap_root(&runtime, &mut expansion);
        let mut scope = Scope::new(context);
        let forms = list_words(&mut scope, expansion)?;
        assert_eq!(symbol_name_string(scope.context(), forms[0])?, "PROGN");
        Ok(())
    })
}

#[test]
fn long_form_definition_propagates_scope_intern_capacity_error() -> Result<(), ObjectError> {
    let mut saw_capacity_error = false;
    let mut succeeded = false;
    for released_cells in 0..HEAP_PRESSURE_ROOTS {
        match expand_long_form_with_heap_pressure(released_cells) {
            Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                saw_capacity_error = true;
            }
            Ok(()) => {
                succeeded = true;
                break;
            }
            Err(error) => return Err(error),
        }
    }
    assert!(saw_capacity_error);
    assert!(
        succeeded,
        "expansion must complete with sufficient heap capacity"
    );
    Ok(())
}

#[test]
fn long_form_definition_rejects_duplicate_group_order_options() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let group = scope.intern(&runtime, "NCL", "PRIMARY-METHODS")?;
    let qualifier = scope.intern(&runtime, "KEYWORD", "PRIMARY")?;
    let order = scope.intern(&runtime, "KEYWORD", "ORDER")?;
    let first = scope.intern(&runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let last = scope.intern(&runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
    let group_fields = [
        scope.get(group).as_word(),
        scope.get(qualifier).as_word(),
        scope.get(order).as_word(),
        scope.get(first).as_word(),
        scope.get(order).as_word(),
        scope.get(last).as_word(),
    ];
    let group_spec = make_list(&mut scope, &runtime, &group_fields)?;
    let group_spec_word = scope.get(group_spec).as_word();
    let groups = make_list(&mut scope, &runtime, &[group_spec_word])?;
    let groups_word = scope.get(groups).as_word();
    let form = long_form_definition(
        &mut scope,
        &runtime,
        "DUPLICATE-GROUP-ORDER",
        groups_word,
        &[],
    )?;
    let form_word = scope.get(form).as_word();
    drop(scope);

    assert_long_form_type_error(&runtime, &mut context, form_word);
    Ok(())
}

#[test]
fn long_form_arguments_require_variables_after_whole_and_rest_markers() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    for (name, marker_name) in [
        ("MISSING-WHOLE-VARIABLE", "&WHOLE"),
        ("MISSING-REST-VARIABLE", "&REST"),
    ] {
        let mut scope = Scope::new(&mut context);
        let arguments = scope.intern(&runtime, "KEYWORD", "ARGUMENTS")?;
        let marker = scope.intern(&runtime, COMMON_LISP, marker_name)?;
        let clause_fields = [scope.get(arguments).as_word(), scope.get(marker).as_word()];
        let clause = make_list(&mut scope, &runtime, &clause_fields)?;
        let clause_word = scope.get(clause).as_word();
        let form = long_form_definition(&mut scope, &runtime, name, Word::NIL, &[clause_word])?;
        let form_word = scope.get(form).as_word();
        drop(scope);

        assert_long_form_type_error(&runtime, &mut context, form_word);
    }
    Ok(())
}

#[test]
fn long_form_arguments_reject_unknown_lambda_list_markers() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let arguments = scope.intern(&runtime, "KEYWORD", "ARGUMENTS")?;
    let value = scope.intern(&runtime, "NCL", "VALUE")?;
    let marker = scope.intern(&runtime, "NCL", "&UNKNOWN")?;
    let clause_fields = [
        scope.get(arguments).as_word(),
        scope.get(value).as_word(),
        scope.get(marker).as_word(),
    ];
    let clause = make_list(&mut scope, &runtime, &clause_fields)?;
    let clause_word = scope.get(clause).as_word();
    let form = long_form_definition(
        &mut scope,
        &runtime,
        "UNKNOWN-ARGUMENT-MARKER",
        Word::NIL,
        &[clause_word],
    )?;
    let form_word = scope.get(form).as_word();
    drop(scope);

    assert_long_form_type_error(&runtime, &mut context, form_word);
    Ok(())
}

#[test]
fn long_form_arguments_reject_keyword_specifier_without_variable() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let arguments = scope.intern(&runtime, "KEYWORD", "ARGUMENTS")?;
    let key_marker = scope.intern(&runtime, COMMON_LISP, "&KEY")?;
    let external = scope.intern(&runtime, "KEYWORD", "EXTERNAL")?;
    let external_word = scope.get(external).as_word();
    let keyword_specifier = make_list(&mut scope, &runtime, &[external_word])?;
    let keyword_specifier_word = scope.get(keyword_specifier).as_word();
    let parameter = make_list(&mut scope, &runtime, &[keyword_specifier_word])?;
    let clause_fields = [
        scope.get(arguments).as_word(),
        scope.get(key_marker).as_word(),
        scope.get(parameter).as_word(),
    ];
    let clause = make_list(&mut scope, &runtime, &clause_fields)?;
    let clause_word = scope.get(clause).as_word();
    let form = long_form_definition(
        &mut scope,
        &runtime,
        "MISSING-KEY-VARIABLE",
        Word::NIL,
        &[clause_word],
    )?;
    let form_word = scope.get(form).as_word();
    drop(scope);

    assert_long_form_type_error(&runtime, &mut context, form_word);
    Ok(())
}

#[test]
fn long_form_generic_function_binding_requires_a_symbol() -> Result<(), ObjectError> {
    let (runtime, mut context) = setup()?;
    let mut scope = Scope::new(&mut context);
    let generic_function = scope.intern(&runtime, "KEYWORD", "GENERIC-FUNCTION")?;
    let clause_fields = [scope.get(generic_function).as_word(), Word::fixnum(9)];
    let clause = make_list(&mut scope, &runtime, &clause_fields)?;
    let clause_word = scope.get(clause).as_word();
    let form = long_form_definition(
        &mut scope,
        &runtime,
        "NON-SYMBOL-GENERIC-FUNCTION-BINDING",
        Word::NIL,
        &[clause_word],
    )?;
    let form_word = scope.get(form).as_word();
    drop(scope);

    assert_long_form_type_error(&runtime, &mut context, form_word);
    Ok(())
}
