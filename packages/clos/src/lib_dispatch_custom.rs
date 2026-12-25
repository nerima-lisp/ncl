use super::{
    BuiltinFunctionCaller, COMMON_LISP, Local, METHOD_COMBINATION_DEFINITION_KEY_NAME,
    METHOD_COMBINATION_FUNCTION_KEY_NAME, MultipleValues, ObjectError, Runtime, Scope, Word,
    argument_precedence, dispatch_list_to_handles, dispatch_push_handle, intern_names,
    lib_dispatch_custom_arguments, lib_dispatch_custom_cache, lib_dispatch_custom_groups,
    lib_method_combination_eval, method_registry, symbol_function, symbol_plist_property,
};

pub struct CustomMethodCombinationDispatch<'args, 'ctx> {
    pub(super) generic_name: ncl_object::Handle<'ctx>,
    pub(super) combination_name: ncl_object::Handle<'ctx>,
    pub(super) combination_options: ncl_object::Handle<'ctx>,
    pub(super) arguments: &'args ncl_object::HandleVec<'ctx>,
    pub(super) argument_list: ncl_object::Handle<'ctx>,
}

const GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME: &str = "%CLOS-GENERIC-FUNCTION-LAMBDA-LIST";

struct EffectiveMethodEvaluation<'dispatch, 'args, 'groups, 'ctx> {
    dispatch: &'dispatch CustomMethodCombinationDispatch<'args, 'ctx>,
    helper: ncl_object::Handle<'ctx>,
    generic_function: ncl_object::Handle<'ctx>,
    groups: &'groups ncl_object::HandleVec<'ctx>,
    unmatched_methods: &'groups ncl_object::HandleVec<'ctx>,
    definition_parts: &'groups ncl_object::HandleVec<'ctx>,
    caller: &'groups mut BuiltinFunctionCaller,
    values: &'groups mut MultipleValues,
}

pub fn dispatch_custom_method_combination<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    dispatch: &CustomMethodCombinationDispatch<'_, 'ctx>,
    values: &mut MultipleValues,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let function_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    let Some(helper_name) = symbol_plist_property(scope, dispatch.combination_name, function_key)?
    else {
        return Ok(None);
    };
    if scope.get(helper_name).as_word() == Word::NIL {
        return Ok(None);
    }
    let definition_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_DEFINITION_KEY_NAME)?;
    let definition = symbol_plist_property(scope, dispatch.combination_name, definition_key)?
        .ok_or(ObjectError::TypeError)?;
    let definition_parts = dispatch_list_to_handles(scope, definition)?;
    let _combination_lambda_list = *definition_parts
        .as_slice()
        .get(2)
        .ok_or(ObjectError::TypeError)?;
    let group_specs = *definition_parts
        .as_slice()
        .get(3)
        .ok_or(ObjectError::TypeError)?;
    let generic_function = scope.root(Local::from_word(symbol_function(
        scope.context(),
        scope.get(dispatch.generic_name).as_word(),
    )?));
    let registry = method_registry(scope, runtime, dispatch.generic_name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    let mut caller = BuiltinFunctionCaller;
    let precedence = argument_precedence(scope, runtime, dispatch.generic_name)?;
    let selection = lib_dispatch_custom_groups::select_custom_method_groups(
        scope,
        runtime,
        group_specs,
        &lib_dispatch_custom_groups::CustomMethodCandidates {
            arguments: dispatch.arguments,
            entries: &entries,
            precedence: &precedence,
        },
        &mut caller,
        values,
    )?;
    if !selection.has_applicable_methods {
        return invoke_no_applicable_method(
            scope,
            runtime,
            generic_function,
            dispatch.arguments,
            &mut caller,
            values,
        )
        .map(Some);
    }
    let groups = selection.groups;
    let unmatched_methods = selection.unmatched_methods;
    let helper_word = symbol_function(scope.context(), scope.get(helper_name).as_word())?;
    let helper = scope.root(Local::from_word(helper_word));
    let mut evaluation = EffectiveMethodEvaluation {
        dispatch,
        helper,
        generic_function,
        groups: &groups,
        unmatched_methods: &unmatched_methods,
        definition_parts: &definition_parts,
        caller: &mut caller,
        values,
    };
    let effective = effective_method_for_dispatch(scope, runtime, &mut evaluation)?;
    let result = lib_method_combination_eval::invoke_custom_effective_method(
        scope,
        runtime,
        effective,
        dispatch.argument_list,
        &mut caller,
        values,
    )?;
    Ok(Some(result))
}

fn effective_method_for_dispatch<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    evaluation: &mut EffectiveMethodEvaluation<'_, '_, '_, 'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let dispatch = evaluation.dispatch;
    let cache_key = lib_dispatch_custom_cache::EffectiveMethodCacheKey {
        generic_name: dispatch.generic_name,
        builder: evaluation.helper,
        options: dispatch.combination_options,
        generic_function: evaluation.generic_function,
        groups: evaluation.groups,
        unmatched_methods: evaluation.unmatched_methods,
    };
    if let Some(function) =
        lib_dispatch_custom_cache::cached_effective_method(scope, runtime, &cache_key)?
    {
        return Ok(function);
    }

    let arguments_symbol = lib_method_combination_eval::method_arguments_symbol(scope, runtime)?;
    let arguments_lambda_list = lib_dispatch_custom_arguments::custom_arguments_lambda_list(
        scope,
        runtime,
        evaluation.definition_parts,
    )?;
    let mapped_arguments = if let Some(arguments_lambda_list) = arguments_lambda_list {
        let lambda_list_key =
            scope.intern(runtime, "NCL", GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME)?;
        let generic_lambda_list =
            symbol_plist_property(scope, dispatch.generic_name, lambda_list_key)?
                .ok_or(ObjectError::TypeError)?;
        lib_dispatch_custom_arguments::map_custom_arguments(
            scope,
            runtime,
            arguments_lambda_list,
            generic_lambda_list,
            arguments_symbol,
            evaluation.caller,
        )?
    } else {
        lib_dispatch_custom_arguments::MappedCustomArguments::new(scope)
    };
    let function = lib_method_combination_eval::compile_custom_effective_method(
        scope,
        runtime,
        &lib_method_combination_eval::CustomEffectiveMethodInput {
            builder: evaluation.helper,
            groups: evaluation.groups,
            unmatched_methods: evaluation.unmatched_methods,
            options: dispatch.combination_options,
            generic_function: evaluation.generic_function,
            whole_form: arguments_symbol,
            mapped_arguments: &mapped_arguments,
        },
        evaluation.caller,
        evaluation.values,
    )?;
    lib_dispatch_custom_cache::cache_effective_method(scope, runtime, &cache_key, function)?;
    Ok(function)
}

pub fn invoke_no_applicable_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generic_function: ncl_object::Handle<'ctx>,
    original_arguments: &ncl_object::HandleVec<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let name = scope.intern(runtime, COMMON_LISP, "NO-APPLICABLE-METHOD")?;
    let function_word = symbol_function(scope.context(), scope.get(name).as_word())?;
    let function = scope.root(Local::from_word(function_word));
    let mut arguments = scope.root_many(&[]);
    dispatch_push_handle(scope, &mut arguments, generic_function);
    for argument in original_arguments.iter().copied() {
        dispatch_push_handle(scope, &mut arguments, argument);
    }
    scope.call_function(runtime, function, &arguments, caller, values)
}

pub fn argument_optional_supplied_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: ncl_object::Handle<'ctx>,
    index: usize,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [not, null] = intern_names(
        scope,
        runtime,
        [(COMMON_LISP, "NOT"), (COMMON_LISP, "NULL")],
    )?;
    let tail = argument_nthcdr_form(scope, runtime, arguments, index)?;
    let empty = make_form(scope, runtime, &[null, tail])?;
    make_form(scope, runtime, &[not, empty])
}

pub fn argument_nth_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: ncl_object::Handle<'ctx>,
    index: usize,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let nth = scope.intern(runtime, COMMON_LISP, "NTH")?;
    let index = scope.root(Local::from_word(Word::fixnum(
        i64::try_from(index).map_err(|_| ObjectError::Layout)?,
    )));
    make_form(scope, runtime, &[nth, index, arguments])
}

pub fn argument_nthcdr_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: ncl_object::Handle<'ctx>,
    index: usize,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let nthcdr = scope.intern(runtime, COMMON_LISP, "NTHCDR")?;
    let index = scope.root(Local::from_word(Word::fixnum(
        i64::try_from(index).map_err(|_| ObjectError::Layout)?,
    )));
    make_form(scope, runtime, &[nthcdr, index, arguments])
}

pub fn make_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    fields: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut values = scope.root_many(&[]);
    for field in fields.iter().copied() {
        dispatch_push_handle(scope, &mut values, field);
    }
    scope.make_list(runtime, &values)
}

pub fn quote_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    value: Word,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let quote = scope.intern(runtime, COMMON_LISP, "QUOTE")?;
    let quote = scope.get(quote).as_word();
    let values = scope.root_many(&[Local::from_word(quote), Local::from_word(value)]);
    scope.make_list(runtime, &values)
}
