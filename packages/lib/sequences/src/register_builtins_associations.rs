use super::super::{
    LIST, OBJECT, ONE_OBJECT, TWO_OBJECTS, acons_builtin, copy_alist_builtin, direct_descriptor,
    getf_builtin, register_adapted, register_direct,
};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, LambdaList, Local, MultipleValues, ObjectError,
    Runtime, Scope, ThreadContext, Word,
};

fn pairlis(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let keys = args.required(0)?;
    let data = args.required(1)?;
    let alist = args.get(2).unwrap_or(Word::NIL);
    if alist != Word::NIL && !alist.is_cons() {
        return Err(ObjectError::TypeError);
    }
    let mut scope = Scope::new(ctx);
    let keys = scope.root::<Word>(Local::from_word(keys));
    let data = scope.root::<Word>(Local::from_word(data));
    let mut result = scope.root::<Word>(Local::from_word(alist));
    loop {
        let key_list = scope.get(keys).as_word();
        let data_list = scope.get(data).as_word();
        if key_list == Word::NIL && data_list == Word::NIL {
            values.clear();
            return Ok(scope.get(result).as_word());
        }
        if !key_list.is_cons() || !data_list.is_cons() {
            return Err(ObjectError::TypeError);
        }
        let key = scope.car(keys)?.as_word();
        let key = scope.root::<Word>(Local::from_word(key));
        let datum = scope.car(data)?.as_word();
        let datum = scope.root::<Word>(Local::from_word(datum));
        let pair = scope.make_cons(runtime, key, datum)?;
        result = scope.make_cons(runtime, pair, result)?;
        let next_key = scope.cdr(keys)?.as_word();
        scope.set(keys, Local::from_word(next_key));
        let next_data = scope.cdr(data)?.as_word();
        scope.set(data, Local::from_word(next_data));
    }
}

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_direct(
        runtime,
        ctx,
        "ACONS",
        direct_descriptor(&[OBJECT, OBJECT, OBJECT]),
        acons_builtin,
    )?;
    register_direct(
        runtime,
        ctx,
        "COPY-ALIST",
        direct_descriptor(&[LIST]),
        copy_alist_builtin,
    )?;
    register_adapted(
        runtime,
        ctx,
        "GETF",
        Builtin {
            lambda_list: LambdaList::with_optional(TWO_OBJECTS, ONE_OBJECT),
            convention: BuiltinConvention::Adapted,
        },
        getf_builtin,
    )?;
    register_adapted(
        runtime,
        ctx,
        "PAIRLIS",
        Builtin {
            lambda_list: LambdaList::with_optional(&[LIST, LIST], &[LIST]),
            convention: BuiltinConvention::Adapted,
        },
        pairlis,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairlis_rejects_wrong_arity_and_preserves_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let mut unregistered = ThreadContext::new();
        let mut values = MultipleValues::new();
        assert!(matches!(
            pairlis(
                &mut unregistered,
                &runtime,
                &BuiltinArgs::new(&[]),
                &mut values
            ),
            Err(ObjectError::TypeError)
        ));
        assert!(matches!(
            pairlis(
                &mut unregistered,
                &runtime,
                &BuiltinArgs::new(&[list, list]),
                &mut values
            ),
            Err(ObjectError::Storage(_))
        ));
    }

    #[test]
    fn pairlis_clears_previous_multiple_values() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        assert_eq!(
            pairlis(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL]),
                &mut values
            ),
            Ok(Word::NIL)
        );
        assert!(!values.is_explicit());
        assert!(values.is_empty());
    }
}
