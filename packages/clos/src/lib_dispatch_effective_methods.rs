use super::{
    Local, MultipleValues, ObjectError, Runtime, Scope, Word, call_method,
    dispatch_list_to_handles, dispatch_push_handle, remaining_methods,
    short_combination_descriptor, symbol_function,
};

#[derive(Clone, Copy)]
pub enum ShortMethodCombination {
    And,
    Or,
    Progn,
    Plus,
    Append,
    List,
    Max,
    Min,
    Nconc,
}

#[expect(
    clippy::too_many_arguments,
    reason = "The custom operator needs the selected methods and active call state."
)]
pub fn invoke_custom_short_effective_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let descriptor =
        short_combination_descriptor(scope, runtime, combination)?.ok_or(ObjectError::TypeError)?;
    let descriptor = dispatch_list_to_handles(scope, descriptor)?;
    let [operator, identity] = descriptor.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let identity = scope.get(*identity).as_word() != Word::NIL;
    let operator = *operator;
    let nil = scope.root(Local::from_word(Word::NIL));
    let mut results = scope.root_many(&[]);
    for function in primary.iter().copied() {
        let result = call_method(
            scope,
            runtime,
            function,
            arguments,
            argument_list,
            nil,
            caller,
            values,
        )?;
        dispatch_push_handle(scope, &mut results, result);
    }
    if let [only] = results.as_slice()
        && identity
    {
        return Ok(*only);
    }
    let function = symbol_function(scope.context(), scope.get(operator).as_word())?;
    let function = scope.root(Local::from_word(function));
    scope.call_function(runtime, function, &results, caller, values)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Standard method combination receives each method group and the active call state separately."
)]
pub fn invoke_standard_effective_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    before: &ncl_object::HandleVec<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    after: &ncl_object::HandleVec<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    for function in before.iter().copied() {
        let nil = scope.root(Local::from_word(Word::NIL));
        call_method(
            scope,
            runtime,
            function,
            arguments,
            argument_list,
            nil,
            caller,
            values,
        )?;
    }
    let first = *primary
        .as_slice()
        .first()
        .ok_or(ObjectError::UndefinedFunction)?;
    let rest = remaining_methods(scope, primary);
    let next = scope.make_list(runtime, &rest)?;
    let result = call_method(
        scope,
        runtime,
        first,
        arguments,
        argument_list,
        next,
        caller,
        values,
    )?;
    let returned_values = if values.is_explicit() {
        scope.root_many(
            &values
                .as_slice()
                .iter()
                .copied()
                .map(Local::<Word>::from_word)
                .collect::<Vec<_>>(),
        )
    } else {
        scope.root_many(&[Local::from_word(scope.get(result).as_word())])
    };
    for function in after.iter().copied() {
        let nil = scope.root(Local::from_word(Word::NIL));
        call_method(
            scope,
            runtime,
            function,
            arguments,
            argument_list,
            nil,
            caller,
            values,
        )?;
    }
    let returned = returned_values
        .iter()
        .map(|value| scope.get(*value).as_word())
        .collect::<Vec<_>>();
    values.set(&returned);
    Ok(result)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Short method combination receives its operator, name, primary methods, and active call state."
)]
pub fn invoke_short_effective_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ShortMethodCombination,
    combination_name: ncl_object::Handle<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let nil = scope.root(Local::from_word(Word::NIL));
    match combination {
        ShortMethodCombination::And => {
            let mut last = None;
            for function in primary.iter().copied() {
                let result = call_method(
                    scope,
                    runtime,
                    function,
                    arguments,
                    argument_list,
                    nil,
                    caller,
                    values,
                )?;
                if scope.get(result).as_word() == Word::NIL {
                    return Ok(result);
                }
                last = Some(result);
            }
            last.ok_or(ObjectError::UndefinedFunction)
        }
        ShortMethodCombination::Or => {
            let mut last = None;
            for function in primary.iter().copied() {
                let result = call_method(
                    scope,
                    runtime,
                    function,
                    arguments,
                    argument_list,
                    nil,
                    caller,
                    values,
                )?;
                if scope.get(result).as_word() != Word::NIL {
                    return Ok(result);
                }
                last = Some(result);
            }
            last.ok_or(ObjectError::UndefinedFunction)
        }
        ShortMethodCombination::Progn => {
            let mut last = None;
            for function in primary.iter().copied() {
                last = Some(call_method(
                    scope,
                    runtime,
                    function,
                    arguments,
                    argument_list,
                    nil,
                    caller,
                    values,
                )?);
            }
            last.ok_or(ObjectError::UndefinedFunction)
        }
        ShortMethodCombination::Plus
        | ShortMethodCombination::Append
        | ShortMethodCombination::List
        | ShortMethodCombination::Max
        | ShortMethodCombination::Min
        | ShortMethodCombination::Nconc => {
            let mut results = scope.root_many(&[]);
            for function in primary.iter().copied() {
                let result = call_method(
                    scope,
                    runtime,
                    function,
                    arguments,
                    argument_list,
                    nil,
                    caller,
                    values,
                )?;
                let result = scope.root(Local::from_word(scope.get(result).as_word()));
                dispatch_push_handle(scope, &mut results, result);
            }
            let operator_word =
                symbol_function(scope.context(), scope.get(combination_name).as_word())?;
            let operator = scope.root(Local::from_word(operator_word));
            scope.call_function(runtime, operator, &results, caller, values)
        }
    }
}
