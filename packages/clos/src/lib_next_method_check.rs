/// `methods` and then the name of their generic function. A continuation keeps
/// the name after its last method, so that `CALL-NEXT-METHOD` can select the
/// methods of the same generic function again.
fn methods_with_generic_name<'ctx>(
    scope: &mut Scope<'ctx>,
    methods: &[Word],
    generic_name: ncl_object::Handle<'ctx>,
) -> ncl_object::HandleVec<'ctx> {
    let mut named = scope.root_many(
        &methods
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    dispatch_push_handle(scope, &mut named, generic_name);
    named
}

fn is_generic_name<'ctx>(scope: &Scope<'ctx>, value: ncl_object::Handle<'ctx>) -> bool {
    matches!(
        classify_object(scope.context(), scope.get(value).as_word()),
        ObjectRef::Symbol(_)
    )
}

/// The methods of a continuation, without the name that may follow them.
fn methods_only<'ctx>(
    scope: &mut Scope<'ctx>,
    methods: &ncl_object::HandleVec<'ctx>,
) -> ncl_object::HandleVec<'ctx> {
    let words = methods
        .iter()
        .copied()
        .filter(|method| !is_generic_name(scope, *method))
        .map(|method| Local::from_word(scope.get(method).as_word()))
        .collect::<Vec<_>>();
    scope.root_many(&words)
}

/// What is left of a continuation after its first method: empty, not a lone
/// name, when no method is left.
fn remaining_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    methods: &ncl_object::HandleVec<'ctx>,
) -> ncl_object::HandleVec<'ctx> {
    let rest = tail_handles(scope, methods);
    if let [only] = rest.as_slice()
        && is_generic_name(scope, *only)
    {
        return scope.root_many(&[]);
    }
    rest
}

/// The rest of the list `continuation`: `NIL`, not a lone name, when no method
/// is left.
fn next_continuation(ctx: &ThreadContext, continuation: Word) -> Result<Word, ObjectError> {
    let rest = cdr(ctx, continuation)?;
    let only_name = rest.is_cons()
        && cdr(ctx, rest)? == Word::NIL
        && matches!(classify_object(ctx, car(ctx, rest)?), ObjectRef::Symbol(_));
    Ok(if only_name { Word::NIL } else { rest })
}

/// The generic function name that a continuation carries.
fn continuation_generic_name<'ctx>(
    scope: &mut Scope<'ctx>,
    continuation: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let is_core = |scope: &Scope<'ctx>, value: ncl_object::Handle<'ctx>| {
        matches!(
            classify_object(scope.context(), scope.get(value).as_word()),
            ObjectRef::SimpleVector(_)
        )
    };
    let mut last = continuation;
    if !is_core(scope, last) {
        let methods = dispatch_list_to_handles(scope, last)?;
        let Some(end) = methods.as_slice().last().copied() else {
            return Ok(None);
        };
        last = end;
    }
    if is_core(scope, last) {
        let primary = simple_vector_ref(scope.context(), scope.get(last).as_word(), 3)?;
        let primary = scope.root(Local::from_word(primary));
        let methods = dispatch_list_to_handles(scope, primary)?;
        let Some(end) = methods.as_slice().last().copied() else {
            return Ok(None);
        };
        last = end;
    }
    Ok(is_generic_name(scope, last).then_some(last))
}

/// The method objects applicable to `arguments`, most specific first.
fn applicable_method_words<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let registry = method_registry(scope, runtime, name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    let applicable =
        lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, &entries)?;
    let mut methods = scope.root_many(&[]);
    for entry in applicable {
        let method = *entry.fields.as_slice().get(3).ok_or(ObjectError::Layout)?;
        dispatch_push_handle(scope, &mut methods, method);
    }
    Ok(methods)
}

fn same_words<'ctx>(
    scope: &Scope<'ctx>,
    left: &ncl_object::HandleVec<'ctx>,
    right: &ncl_object::HandleVec<'ctx>,
) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(left, right)| scope.get(*left).as_word() == scope.get(*right).as_word())
}

/// CLHS CALL-NEXT-METHOD: signals an error unless the changed arguments have the
/// same ordered set of applicable methods as the `original` ones.
fn require_same_applicable_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    continuation: ncl_object::Handle<'ctx>,
    original: ncl_object::Handle<'ctx>,
    supplied: &ncl_object::HandleVec<'ctx>,
) -> Result<(), ObjectError> {
    let original = dispatch_list_to_handles(scope, original)?;
    if same_words(scope, &original, supplied) {
        return Ok(());
    }
    let Some(name) = continuation_generic_name(scope, continuation)? else {
        return Ok(());
    };
    let expected = applicable_method_words(scope, runtime, name, &original)?;
    let actual = applicable_method_words(scope, runtime, name, supplied)?;
    if same_words(scope, &expected, &actual) {
        return Ok(());
    }
    let control = scope.make_string(
        runtime,
        &"The arguments of CALL-NEXT-METHOD change the applicable methods of ~S."
            .chars()
            .collect::<Vec<_>>(),
    )?;
    let arguments = scope.root_many(&[Local::from_word(scope.get(name).as_word())]);
    let arguments = scope.make_list(runtime, &arguments)?;
    let error = ncl_object::LispError::SimpleError {
        format_control: scope.get(control).as_word(),
        format_arguments: scope.get(arguments).as_word(),
    };
    scope.context_mut().set_pending_lisp_error(error);
    Err(ObjectError::TypeError)
}

#[cfg(test)]
#[path = "tests/next_method_check_tests.rs"]
mod next_method_check_tests;
