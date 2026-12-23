use super::{access_form, setf_expansion, temporary_variables};
use crate::{fresh_symbol, list};
use ncl_object::{
    Local, ObjectError, ObjectRef, Runtime, Scope, SetfExpansion, ThreadContext, Word,
    classify_object,
};

pub(in crate::setf) fn function_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: Word,
    arguments: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    if !matches!(classify_object(ctx, operator), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    let mut scope = Scope::new(ctx);
    let operator = scope.root(Local::<Word>::from_word(operator));
    let arguments = scope.root_many(
        &arguments
            .iter()
            .copied()
            .map(Local::<Word>::from_word)
            .collect::<Vec<_>>(),
    );
    let temporaries = temporary_variables(&mut scope, runtime, arguments.len())?;
    let store = fresh_symbol(scope.context_mut(), runtime)?;
    let store = scope.root(Local::<Word>::from_word(store));
    let setf = scope.intern(runtime, "COMMON-LISP", "SETF")?;
    let name_parts = [scope.get(setf).as_word(), scope.get(operator).as_word()];
    let name = list(scope.context_mut(), runtime, &name_parts)?;
    let name = scope.root(Local::<Word>::from_word(name));
    let function = scope.intern(runtime, "COMMON-LISP", "FUNCTION")?;
    let function_parts = [scope.get(function).as_word(), scope.get(name).as_word()];
    let function = list(scope.context_mut(), runtime, &function_parts)?;
    let function = scope.root(Local::<Word>::from_word(function));
    let funcall = scope.intern(runtime, "COMMON-LISP", "FUNCALL")?;
    let mut call = vec![
        scope.get(funcall).as_word(),
        scope.get(function).as_word(),
        scope.get(store).as_word(),
    ];
    call.extend(
        temporaries
            .as_slice()
            .iter()
            .map(|temporary| scope.get(*temporary).as_word()),
    );
    let call = list(scope.context_mut(), runtime, &call)?;
    let call = scope.root(Local::<Word>::from_word(call));
    let access = access_form(&mut scope, runtime, operator, &temporaries)?;
    Ok(setf_expansion(
        &scope,
        &arguments,
        &temporaries,
        &[store],
        call,
        access,
    ))
}
