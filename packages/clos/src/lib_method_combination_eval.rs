use super::lib_dispatch_custom_arguments::{MappedCustomArguments, bind_values};
use super::{
    Builtin, BuiltinArgs, BuiltinFunctionCaller, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, COMMON_LISP, FunctionObject, LambdaList, Local, MultipleValues,
    ObjectError, Runtime, Scope, ThreadContext, Word, call_method, dispatch_list_to_handles,
    dispatch_push_handle, intern_names, method_entry, symbol_function, symbol_name_string,
};

static METHOD_FUNCTION_ALIAS_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

const METHOD_ARGUMENTS_NAME: &str = "%CLOS-METHOD-ARGUMENTS";
const MAKE_METHOD_RAW_ARGUMENTS_NAME: &str = "%CLOS-MAKE-METHOD-RAW-ARGUMENTS";
const FORM_ARGUMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("FORM"),
    ty: ncl_object::ParameterType::Any,
};
const ARGUMENTS_ARGUMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ARGUMENTS"),
    ty: ncl_object::ParameterType::Any,
};
const FUNCTION_ARGUMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("FUNCTION"),
    ty: ncl_object::ParameterType::Any,
};
const NEXT_METHODS_ARGUMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("NEXT-METHODS"),
    ty: ncl_object::ParameterType::Any,
};
const METHOD_ARGUMENTS: &[ncl_object::Parameter] = &[FORM_ARGUMENT, ARGUMENTS_ARGUMENT];
const METHOD_INVOCATION_ARGUMENTS: &[ncl_object::Parameter] =
    &[FUNCTION_ARGUMENT, NEXT_METHODS_ARGUMENT, ARGUMENTS_ARGUMENT];

pub fn registrations() -> [super::Registration; 3] {
    [
        method_combination_registration(
            "%CLOS-EXPAND-CALL-METHOD",
            METHOD_ARGUMENTS,
            expand_call_method_builtin,
        ),
        method_combination_registration(
            "%CLOS-EXPAND-MAKE-METHOD",
            &[FORM_ARGUMENT],
            expand_make_method_builtin,
        ),
        method_combination_registration(
            "%CLOS-INVOKE-METHOD",
            METHOD_INVOCATION_ARGUMENTS,
            invoke_method_builtin,
        ),
    ]
}

fn method_combination_registration(
    name: &'static str,
    parameters: &'static [ncl_object::Parameter],
    callback: ncl_object::RustBuiltin,
) -> super::Registration {
    super::Registration {
        identifier: BuiltinIdentifier::new(BuiltinPackage::NclMop, BuiltinName::new(name)),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::fixed(parameters),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            callback,
            |args| {
                Ok((0..args.len())
                    .filter_map(|index| args.get(index))
                    .collect())
            },
        ),
    }
}

pub fn method_arguments_symbol<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    scope.intern(runtime, "NCL", METHOD_ARGUMENTS_NAME)
}

pub struct CustomEffectiveMethodInput<'a, 'ctx> {
    pub builder: ncl_object::Handle<'ctx>,
    pub groups: &'a ncl_object::HandleVec<'ctx>,
    pub unmatched_methods: &'a ncl_object::HandleVec<'ctx>,
    pub options: ncl_object::Handle<'ctx>,
    pub generic_function: ncl_object::Handle<'ctx>,
    pub whole_form: ncl_object::Handle<'ctx>,
    pub mapped_arguments: &'a MappedCustomArguments<'ctx>,
}

pub fn compile_custom_effective_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    input: &CustomEffectiveMethodInput<'_, 'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut groups = scope.root_many(&[]);
    for group in input.groups.iter().copied() {
        let entries = dispatch_list_to_handles(scope, group)?;
        let mut methods = scope.root_many(&[]);
        for entry in entries.iter().copied() {
            let fields = dispatch_list_to_handles(scope, entry)?;
            let method = *fields.as_slice().get(3).ok_or(ObjectError::Layout)?;
            dispatch_push_handle(scope, &mut methods, method);
        }
        let group = scope.make_list(runtime, &methods)?;
        dispatch_push_handle(scope, &mut groups, group);
    }
    let groups = scope.make_list(runtime, &groups)?;
    let unmatched_methods = scope.make_list(runtime, input.unmatched_methods)?;
    let mapped_arguments = scope.make_list(runtime, &input.mapped_arguments.forms)?;
    let builder_arguments = scope.root_many(&[
        Local::from_word(scope.get(groups).as_word()),
        Local::from_word(scope.get(unmatched_methods).as_word()),
        Local::from_word(scope.get(input.options).as_word()),
        Local::from_word(scope.get(input.generic_function).as_word()),
        Local::from_word(scope.get(input.whole_form).as_word()),
        Local::from_word(scope.get(mapped_arguments).as_word()),
    ]);
    let effective_form =
        scope.call_function(runtime, input.builder, &builder_arguments, caller, values)?;
    let effective_form = scope.root(Local::from_word(scope.get(effective_form).as_word()));
    let effective_form = bind_values(
        scope,
        runtime,
        &input.mapped_arguments.value_bindings,
        effective_form,
    )?;
    let function_form = effective_method_function_form(scope, runtime, effective_form)?;
    let eval_name = scope.intern(runtime, COMMON_LISP, "EVAL")?;
    let eval = scope.root(Local::from_word(symbol_function(
        scope.context(),
        scope.get(eval_name).as_word(),
    )?));
    let function_form = scope.root(Local::<Word>::from_word(scope.get(function_form).as_word()));
    let eval_arguments = scope.root_many(&[Local::from_word(scope.get(function_form).as_word())]);
    let function = scope.call_function(runtime, eval, &eval_arguments, caller, values)?;
    FunctionObject::try_from(scope.get(function).as_word())?;
    Ok(function)
}

pub fn invoke_custom_effective_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: ncl_object::Handle<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let arguments = scope.root_many(&[Local::from_word(scope.get(argument_list).as_word())]);
    scope.call_function(runtime, function, &arguments, caller, values)
}

pub fn invoke_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let function = scope.root(Local::from_word(args.required(0)?));
    let next = scope.root(Local::from_word(args.required(1)?));
    let argument_list = scope.root(Local::from_word(args.required(2)?));
    let arguments =
        scope.list_to_handle_vec(Local::from_word(scope.get(argument_list).as_word()))?;
    let mut caller = BuiltinFunctionCaller;
    let result = call_method(
        &mut scope,
        runtime,
        function,
        &arguments,
        argument_list,
        next,
        &mut caller,
        values,
    )?;
    Ok(scope.get(result).as_word())
}

pub fn expand_call_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let form = scope.root(Local::from_word(args.required(0)?));
    let arguments = scope.root(Local::from_word(args.required(1)?));
    let fields = dispatch_list_to_handles(&mut scope, form)?;
    let method = *fields.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let function = expand_method_form(&mut scope, runtime, method)?;
    let next_functions = if let Some(next) = fields.as_slice().get(2).copied() {
        let methods = dispatch_list_to_handles(&mut scope, next)?;
        let mut functions = scope.root_many(&[]);
        for method in methods.iter().copied() {
            let function = expand_method_form(&mut scope, runtime, method)?;
            dispatch_push_handle(&mut scope, &mut functions, function);
        }
        let list = scope.intern(runtime, COMMON_LISP, "LIST")?;
        let mut function_list_form = scope.root_many(&[]);
        dispatch_push_handle(&mut scope, &mut function_list_form, list);
        for function in functions.iter().copied() {
            dispatch_push_handle(&mut scope, &mut function_list_form, function);
        }
        scope.make_list(runtime, &function_list_form)?
    } else {
        scope.root(Local::from_word(Word::NIL))
    };
    let operator = scope.intern(runtime, "NCL-MOP", "%CLOS-INVOKE-METHOD")?;
    let function = scope.root(Local::from_word(scope.get(function).as_word()));
    let next_functions = scope.root(Local::from_word(scope.get(next_functions).as_word()));
    let expansion = make_eval_form(
        &mut scope,
        runtime,
        &[operator, function, next_functions, arguments],
    )?;
    Ok(scope.get(expansion).as_word())
}

pub fn expand_make_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let form = scope.root(Local::from_word(args.required(0)?));
    let function = expand_make_method_form(&mut scope, runtime, form)?;
    Ok(scope.get(function).as_word())
}

fn effective_method_function_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    effective_form: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [
        function,
        lambda,
        macrolet,
        whole,
        rest,
        transformer_form,
        ignored_arguments,
        call_method,
        make_method,
        call_method_expander,
        make_method_expander,
        arguments,
    ] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "FUNCTION"),
            (COMMON_LISP, "LAMBDA"),
            (COMMON_LISP, "MACROLET"),
            (COMMON_LISP, "&WHOLE"),
            (COMMON_LISP, "&REST"),
            ("NCL", "FORM"),
            ("NCL", "%IGNORED-MACRO-ARGUMENTS"),
            (COMMON_LISP, "CALL-METHOD"),
            (COMMON_LISP, "MAKE-METHOD"),
            ("NCL-MOP", "%CLOS-EXPAND-CALL-METHOD"),
            ("NCL-MOP", "%CLOS-EXPAND-MAKE-METHOD"),
            ("NCL", METHOD_ARGUMENTS_NAME),
        ],
    )?;
    let quoted_arguments = quoted_eval_symbol(scope, runtime, arguments)?;
    let call_method_body = make_eval_form(
        scope,
        runtime,
        &[call_method_expander, transformer_form, quoted_arguments],
    )?;
    let make_method_body =
        make_eval_form(scope, runtime, &[make_method_expander, transformer_form])?;
    let transformer_lambda_list = make_eval_form(
        scope,
        runtime,
        &[whole, transformer_form, rest, ignored_arguments],
    )?;
    let call_method_binding = make_eval_form(
        scope,
        runtime,
        &[call_method, transformer_lambda_list, call_method_body],
    )?;
    let make_method_binding = make_eval_form(
        scope,
        runtime,
        &[make_method, transformer_lambda_list, make_method_body],
    )?;
    let macro_bindings =
        make_eval_form(scope, runtime, &[call_method_binding, make_method_binding])?;
    let macrolet_form =
        make_eval_form(scope, runtime, &[macrolet, macro_bindings, effective_form])?;
    let lambda_list = make_eval_form(scope, runtime, &[arguments])?;
    let lambda_form = make_eval_form(scope, runtime, &[lambda, lambda_list, macrolet_form])?;
    make_eval_form(scope, runtime, &[function, lambda_form])
}

fn quoted_eval_symbol<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    symbol: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let quote = scope.intern(runtime, COMMON_LISP, "QUOTE")?;
    make_eval_form(scope, runtime, &[quote, symbol])
}

fn expand_method_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    method: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let method = if scope.get(method).as_word().is_cons() {
        method
    } else {
        method_entry(scope, method)?
    };
    let fields = dispatch_list_to_handles(scope, method)?;
    let is_make_method = fields.as_slice().first().copied().is_some_and(|operator| {
        let operator = scope.get(operator).as_word();
        !operator.is_cons()
            && symbol_name_string(scope.context(), operator).is_ok_and(|name| name == "MAKE-METHOD")
    });
    if is_make_method {
        return expand_make_method_form(scope, runtime, method);
    }
    let function = *fields.as_slice().get(2).ok_or(ObjectError::TypeError)?;
    let id = METHOD_FUNCTION_ALIAS_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = scope.intern(runtime, "NCL", &format!("%CLOS-METHOD-FUNCTION-{id}"))?;
    // Interning the alias allocates, so the function is read after it.
    let function = FunctionObject::try_from(scope.get(function).as_word())?;
    let name_word = scope.get(name).as_word();
    scope.context_mut().write_object_slot(
        name_word,
        ncl_object::symbol_offset::FUNCTION,
        function.as_word(),
    )?;
    let function = scope.intern(runtime, COMMON_LISP, "FUNCTION")?;
    make_eval_form(scope, runtime, &[function, name])
}

fn expand_make_method_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let fields = dispatch_list_to_handles(scope, form)?;
    let [_, method_form] = fields.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let [
        function,
        lambda,
        rest,
        raw_arguments,
        arguments,
        let_symbol,
        nthcdr,
    ] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "FUNCTION"),
            (COMMON_LISP, "LAMBDA"),
            (COMMON_LISP, "&REST"),
            ("NCL", MAKE_METHOD_RAW_ARGUMENTS_NAME),
            ("NCL", METHOD_ARGUMENTS_NAME),
            (COMMON_LISP, "LET"),
            (COMMON_LISP, "NTHCDR"),
        ],
    )?;
    let index = scope.root(Local::from_word(Word::fixnum(2)));
    let tail = make_eval_form(scope, runtime, &[nthcdr, index, raw_arguments])?;
    let binding = make_eval_form(scope, runtime, &[arguments, tail])?;
    let bindings = make_eval_form(scope, runtime, &[binding])?;
    let body = make_eval_form(scope, runtime, &[let_symbol, bindings, *method_form])?;
    let lambda_list = make_eval_form(scope, runtime, &[rest, raw_arguments])?;
    let lambda_form = make_eval_form(scope, runtime, &[lambda, lambda_list, body])?;
    make_eval_form(scope, runtime, &[function, lambda_form])
}

fn make_eval_form<'ctx>(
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

#[cfg(test)]
#[path = "tests/method_form_gc_tests.rs"]
mod method_form_gc_tests;
