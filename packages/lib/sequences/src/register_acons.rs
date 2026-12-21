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
    use crate::tests_support::{Must, check, check_eq, is_storage_error};

    #[test]
    fn acons_rejects_wrong_arity_and_propagates_allocation_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        let mut values = MultipleValues::new();
        check_eq(
            acons_builtin(&mut ctx, &runtime, &BuiltinArgs::new(&[]), &mut values),
            Err(ObjectError::TypeError),
        );
        check(is_storage_error(&acons_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[Word::NIL, Word::NIL, Word::NIL]),
            &mut values,
        )));
    }

    #[test]
    fn acons_clears_previous_multiple_values() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        check(
            acons_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL, Word::NIL]),
                &mut values,
            )
            .is_ok(),
        );
        check(!values.is_explicit());
        check(values.is_empty());
    }
}
