/// CLHS 3.5.1: the value of each `accepted` keyword argument, leftmost first.
/// Signals PROGRAM-ERROR for an odd number of arguments, for a key that is not a
/// symbol and, without `:ALLOW-OTHER-KEYS`, for a key that is not accepted.
fn keyword_arguments<'ctx, const N: usize>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments: &[ncl_object::Handle<'ctx>],
    accepted: [&str; N],
) -> Result<[Option<ncl_object::Handle<'ctx>>; N], ObjectError> {
    let (pairs, remainder) = arguments.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(keyword_program_error(
            scope,
            ncl_object::ProgramError::OddKeywordArguments,
        ));
    }
    let keys = intern_names(scope, runtime, accepted.map(|name| ("KEYWORD", name)))?;
    let allow = scope.intern(runtime, "KEYWORD", "ALLOW-OTHER-KEYS")?;
    let allow = scope.get(allow).as_word();
    let allowed = pairs
        .iter()
        .find(|[key, _]| scope.get(*key).as_word() == allow)
        .is_some_and(|[_, value]| scope.get(*value).as_word() != Word::NIL);
    let mut values = [None; N];
    for &[key, value] in pairs {
        let word = scope.get(key).as_word();
        let position = keys
            .iter()
            .position(|accepted| scope.get(*accepted).as_word() == word);
        let is_symbol = matches!(classify_object(scope.context(), word), ObjectRef::Symbol(_));
        match position.and_then(|position| values.get_mut(position)) {
            Some(slot) => {
                slot.get_or_insert(value);
            }
            None if word == allow || (allowed && is_symbol) => {}
            None => {
                return Err(keyword_program_error(
                    scope,
                    ncl_object::ProgramError::UnknownKeyword,
                ));
            }
        }
    }
    Ok(values)
}

const fn keyword_program_error(
    scope: &mut Scope<'_>,
    error: ncl_object::ProgramError,
) -> ObjectError {
    scope
        .context_mut()
        .set_pending_lisp_error(ncl_object::LispError::ProgramError(error));
    ObjectError::TypeError
}

/// The arguments of a builtin after its first one.
fn rest_argument_handles<'ctx>(
    scope: &mut Scope<'ctx>,
    args: &BuiltinArgs<'_>,
) -> ncl_object::HandleVec<'ctx> {
    let rest = args.as_slice().get(1..).unwrap_or(&[]);
    scope.root_many(
        &rest
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
#[path = "tests/object_protocol_tests.rs"]
mod object_protocol_tests;
