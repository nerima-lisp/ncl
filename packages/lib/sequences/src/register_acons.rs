use ncl_object::{
    BuiltinArgs, Local, MultipleValues, ObjectError, Runtime, Scope, ThreadContext, Word,
};

pub(super) fn acons_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [key, value, tail] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let mut scope = Scope::new(ctx);
    let key = scope.root::<Word>(Local::from_word(*key));
    let value = scope.root::<Word>(Local::from_word(*value));
    let tail = scope.root::<Word>(Local::from_word(*tail));
    scope.make_cons(runtime, key, value).and_then(|pair| {
        scope.make_cons(runtime, pair, tail).map(|result| {
            values.clear();
            scope.get(result).as_word()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acons_rejects_wrong_arity_and_propagates_allocation_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        let mut values = MultipleValues::new();
        assert!(matches!(
            acons_builtin(&mut ctx, &runtime, &BuiltinArgs::new(&[]), &mut values),
            Err(ObjectError::TypeError)
        ));
        assert!(matches!(
            acons_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL, Word::NIL]),
                &mut values,
            ),
            Err(ObjectError::Storage(_))
        ));
    }

    #[test]
    fn acons_clears_previous_multiple_values() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        assert!(
            acons_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL, Word::NIL]),
                &mut values,
            )
            .is_ok()
        );
        assert!(!values.is_explicit());
        assert!(values.is_empty());
    }
}
