use crate::{SetfExpansion, fresh_symbol, list};
use ncl_object::{
    Handle, HandleVec, Local, ObjectError, ObjectRef, Runtime, Scope, ThreadContext, Word,
    classify_object,
};

#[path = "setf_function_place.rs"]
mod function_place;
pub(super) use function_place::function_place;

fn expansion_list<'scope>(
    scope: &mut Scope<'scope>,
    handle: Handle<'scope, Word>,
) -> Result<Vec<Word>, ObjectError> {
    let word = scope.get(handle).as_word();
    let handles = scope.list_to_handle_vec(Local::<Word>::from_word(word))?;
    Ok(handles
        .as_slice()
        .iter()
        .map(|item| scope.get(*item).as_word())
        .collect())
}

fn definition_property<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    operator: Handle<'scope>,
) -> Result<Word, ObjectError> {
    let property = scope.intern(runtime, "NCL", "DEFINITION")?;
    crate::definition_support::get_property(
        scope.context(),
        scope.get(operator).as_word(),
        scope.get(property).as_word(),
    )
}

pub(super) fn defined_expander_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    place: Word,
    operator: Word,
    environment: Word,
) -> Result<Option<SetfExpansion>, ObjectError> {
    let mut scope = Scope::new(ctx);
    let place = scope.root(Local::<Word>::from_word(place));
    let operator = scope.root(Local::<Word>::from_word(operator));
    let environment = scope.root(Local::<Word>::from_word(environment));
    let function = definition_property(&mut scope, runtime, operator)?;
    if function == Word::NIL || function.is_cons() {
        return Ok(None);
    }
    let function = scope.root(Local::<Word>::from_word(function));
    let arguments = scope.root_many(&[
        Local::<Word>::from_word(scope.get(place).as_word()),
        Local::<Word>::from_word(scope.get(environment).as_word()),
    ]);
    let mut values = ncl_object::MultipleValues::new();
    let mut caller = ncl_object::BuiltinFunctionCaller;
    scope.call_function(runtime, function, &arguments, &mut caller, &mut values)?;
    let [temporaries, forms, stores, store_form, access_form] = values.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let temporaries = scope.root(Local::<Word>::from_word(*temporaries));
    let forms = scope.root(Local::<Word>::from_word(*forms));
    let stores = scope.root(Local::<Word>::from_word(*stores));
    let store_form = scope.root(Local::<Word>::from_word(*store_form));
    let access_form = scope.root(Local::<Word>::from_word(*access_form));
    let temporary_variables = expansion_list(&mut scope, temporaries)?;
    let value_forms = expansion_list(&mut scope, forms)?;
    let store_variables = expansion_list(&mut scope, stores)?;
    Ok(Some(SetfExpansion {
        temporary_variables,
        value_forms,
        store_variables,
        store_form: scope.get(store_form).as_word(),
        access_form: scope.get(access_form).as_word(),
    }))
}

pub(super) fn defsetf_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: Word,
    arguments: &[Word],
) -> Result<Option<SetfExpansion>, ObjectError> {
    let mut scope = Scope::new(ctx);
    let operator = scope.root(Local::<Word>::from_word(operator));
    let arguments = scope.root_many(
        &arguments
            .iter()
            .copied()
            .map(Local::<Word>::from_word)
            .collect::<Vec<_>>(),
    );
    let property_value = definition_property(&mut scope, runtime, operator)?;
    if property_value == Word::NIL {
        return Ok(None);
    }
    let property_value = scope.root(Local::<Word>::from_word(property_value));
    let definition_word = scope.get(property_value).as_word();
    let definitions = scope.list_to_handle_vec(Local::<Word>::from_word(definition_word))?;
    let first = definitions
        .as_slice()
        .first()
        .copied()
        .ok_or(ObjectError::TypeError)?;
    let first_word = scope.get(first).as_word();
    let is_short = first_word != Word::NIL
        && matches!(
            classify_object(scope.context(), first_word),
            ObjectRef::Symbol(_)
        );
    let expansion = if is_short {
        short_expansion(&mut scope, runtime, operator, &arguments, &definitions)?
    } else {
        long_expansion(&mut scope, runtime, operator, &arguments, &definitions)?
    };
    Ok(Some(expansion))
}

fn temporary_variables<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    count: usize,
) -> Result<HandleVec<'scope, Word>, ObjectError> {
    let mut variables = scope.root_many::<Word>(&[]);
    for _ in 0..count {
        let variable = fresh_symbol(scope.context_mut(), runtime)?;
        variables.push(scope, Local::<Word>::from_word(variable));
    }
    Ok(variables)
}

fn access_form<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    operator: Handle<'scope, Word>,
    temporaries: &HandleVec<'scope, Word>,
) -> Result<Handle<'scope, Word>, ObjectError> {
    let mut access = vec![scope.get(operator).as_word()];
    access.extend(
        temporaries
            .as_slice()
            .iter()
            .map(|temporary| scope.get(*temporary).as_word()),
    );
    let access = list(scope.context_mut(), runtime, &access)?;
    Ok(scope.root(Local::<Word>::from_word(access)))
}

fn setf_expansion<'scope>(
    scope: &Scope<'scope>,
    arguments: &HandleVec<'scope, Word>,
    temporaries: &HandleVec<'scope, Word>,
    stores: &[Handle<'scope, Word>],
    store_form: Handle<'scope, Word>,
    access_form: Handle<'scope, Word>,
) -> SetfExpansion {
    SetfExpansion {
        temporary_variables: temporaries
            .as_slice()
            .iter()
            .map(|temporary| scope.get(*temporary).as_word())
            .collect(),
        value_forms: arguments
            .as_slice()
            .iter()
            .map(|argument| scope.get(*argument).as_word())
            .collect(),
        store_variables: stores
            .iter()
            .map(|store| scope.get(*store).as_word())
            .collect(),
        store_form: scope.get(store_form).as_word(),
        access_form: scope.get(access_form).as_word(),
    }
}

fn short_expansion<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    operator: Handle<'scope, Word>,
    arguments: &HandleVec<'scope, Word>,
    definitions: &HandleVec<'scope, Word>,
) -> Result<SetfExpansion, ObjectError> {
    if !(1..=2).contains(&definitions.len()) {
        return Err(ObjectError::TypeError);
    }
    if definitions.len() == 2 {
        let documentation = definitions
            .as_slice()
            .get(1)
            .copied()
            .ok_or(ObjectError::TypeError)?;
        if !matches!(
            classify_object(scope.context(), scope.get(documentation).as_word()),
            ObjectRef::String(_)
        ) {
            return Err(ObjectError::TypeError);
        }
    }
    let updater = *definitions
        .as_slice()
        .first()
        .ok_or(ObjectError::TypeError)?;
    ncl_object::symbol_name(scope.context(), scope.get(updater).as_word())?;
    let temporaries = temporary_variables(scope, runtime, arguments.len())?;
    let store = fresh_symbol(scope.context_mut(), runtime)?;
    let store = scope.root(Local::<Word>::from_word(store));
    let mut call = vec![scope.get(updater).as_word()];
    call.extend(
        temporaries
            .as_slice()
            .iter()
            .map(|temporary| scope.get(*temporary).as_word()),
    );
    call.push(scope.get(store).as_word());
    let call = list(scope.context_mut(), runtime, &call)?;
    let call = scope.root(Local::<Word>::from_word(call));
    let store_form = call;
    let access_form = access_form(scope, runtime, operator, &temporaries)?;
    Ok(setf_expansion(
        scope,
        arguments,
        &temporaries,
        &[store],
        store_form,
        access_form,
    ))
}

/// Call the function DEFSETF stored for a long form.
///
/// It takes one list: the store variables, then the place's temporary variables.
fn long_expansion<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    operator: Handle<'scope, Word>,
    arguments: &HandleVec<'scope, Word>,
    definitions: &HandleVec<'scope, Word>,
) -> Result<SetfExpansion, ObjectError> {
    let [function, _documentation, store_count] = definitions.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    if !matches!(
        classify_object(scope.context(), scope.get(*function).as_word()),
        ObjectRef::Function(_) | ObjectRef::Closure(_)
    ) {
        return Err(ObjectError::TypeError);
    }
    let store_count = scope
        .get(*store_count)
        .as_word()
        .as_fixnum()
        .and_then(|count| usize::try_from(count).ok())
        .ok_or(ObjectError::TypeError)?;
    let temporaries = temporary_variables(scope, runtime, arguments.len())?;
    let stores = temporary_variables(scope, runtime, store_count)?;
    let variables = stores
        .as_slice()
        .iter()
        .chain(temporaries.as_slice())
        .map(|variable| scope.get(*variable).as_word())
        .collect::<Vec<_>>();
    let variables = list(scope.context_mut(), runtime, &variables)?;
    let variables = scope.root_many(&[Local::<Word>::from_word(variables)]);
    let store_form = scope.call_function(
        runtime,
        *function,
        &variables,
        &mut ncl_object::BuiltinFunctionCaller,
        &mut ncl_object::MultipleValues::new(),
    )?;
    let access_form = access_form(scope, runtime, operator, &temporaries)?;
    Ok(setf_expansion(
        scope,
        arguments,
        &temporaries,
        stores.as_slice(),
        store_form,
        access_form,
    ))
}
