use crate::{elements, fresh_symbol, list, symbol};
use ncl_object::{
    Handle, HandleVec, HeapRootedWords, Local, ObjectError, ObjectRef, Runtime, Scope,
    ThreadContext, Word, classify_object,
};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// Build the `&optional` receiver lambda list and the `LET` bindings that give
/// each variable its value, so `LET` decides between lexical and dynamic binding.
fn parameters<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    variables: &HandleVec<'ctx, Word>,
) -> Result<(Vec<Handle<'ctx, Word>>, Handle<'ctx, Word>)> {
    let optional_marker = symbol(scope.context_mut(), runtime, "&OPTIONAL")?;
    let mut lambda_handles = vec![scope.root(Local::<Word>::from_word(optional_marker))];
    let mut binding_handles = Vec::new();
    for variable in variables.iter() {
        let parameter = fresh_symbol(scope.context_mut(), runtime)?;
        let parameter = scope.root(Local::<Word>::from_word(parameter));
        lambda_handles.push(parameter);
        let pair = [
            scope.get(*variable).as_word(),
            scope.get(parameter).as_word(),
        ];
        let binding = list(scope.context_mut(), runtime, &pair)?;
        binding_handles.push(scope.root(Local::<Word>::from_word(binding)));
    }
    let rest_marker = symbol(scope.context_mut(), runtime, "&REST")?;
    lambda_handles.push(scope.root(Local::<Word>::from_word(rest_marker)));
    let rest = fresh_symbol(scope.context_mut(), runtime)?;
    lambda_handles.push(scope.root(Local::<Word>::from_word(rest)));

    let binding_words = binding_handles
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let bindings = list(scope.context_mut(), runtime, &binding_words)?;
    let bindings = scope.root(Local::<Word>::from_word(bindings));
    Ok((lambda_handles, bindings))
}

pub(super) fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[ncl_object::HeapRootedWord],
) -> Result {
    // check-added-lines: allow(index) intentional
    let [variables, value, body @ ..] = values else {
        return Err(ObjectError::TypeError);
    };
    let mut scope = Scope::new(ctx);
    let variable_words = elements(scope.context_mut(), variables.get())?;
    let variables = HeapRootedWords::new(scope.context_mut(), &variable_words)?;
    for variable in variables.iter() {
        if !matches!(
            classify_object(scope.context_mut(), variable.get()),
            ObjectRef::Symbol(_)
        ) {
            return Err(ObjectError::TypeError);
        }
    }
    let variable_handles = scope.root_many(
        &variables
            .iter()
            .map(|variable| Local::<Word>::from_word(variable.get()))
            .collect::<Vec<_>>(),
    );
    let value_handle = scope.root(Local::<Word>::from_word(value.get()));
    let body_handles = scope.root_many(
        &body
            .iter()
            .map(|form| Local::<Word>::from_word(form.get()))
            .collect::<Vec<_>>(),
    );
    let (lambda_handles, bindings_handle) = parameters(&mut scope, runtime, &variable_handles)?;
    let mut let_body = vec![scope.get(bindings_handle).as_word()];
    let_body.extend(
        body_handles
            .iter()
            .map(|handle| scope.get(*handle).as_word()),
    );
    let let_form = super::form(scope.context_mut(), runtime, "LET", &let_body)?;
    let let_handle = scope.root(Local::<Word>::from_word(let_form));

    let lambda_words = lambda_handles
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let lambda_list = list(scope.context_mut(), runtime, &lambda_words)?;
    let lambda_list_handle = scope.root(Local::<Word>::from_word(lambda_list));
    let lambda_body = [
        scope.get(lambda_list_handle).as_word(),
        scope.get(let_handle).as_word(),
    ];
    let lambda_form = super::form(scope.context_mut(), runtime, "LAMBDA", &lambda_body)?;
    let value = scope.get(value_handle).as_word();
    super::form(
        scope.context_mut(),
        runtime,
        "MULTIPLE-VALUE-CALL",
        &[lambda_form, value],
    )
}

#[cfg(test)]
#[path = "multiple_value_bind_tests.rs"]
mod tests;
