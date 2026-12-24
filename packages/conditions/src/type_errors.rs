use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    HeapRootedWord, LispError, ObjectError, Package, Runtime, ThreadContext, Word, make_cons,
};

/// Leave a pending `TYPE-ERROR` for `datum` not being of the type named
/// `expected`, and return the error that carries it.
pub fn type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    expected: &str,
) -> ObjectError {
    pend(ctx, datum, |ctx| common_lisp_symbol(ctx, runtime, expected))
}

/// Leave a pending `TYPE-ERROR` for `datum` not being an index below `bound`,
/// that is of type `(INTEGER 0 (bound))`, and return the error that carries it.
pub fn index_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    bound: usize,
) -> ObjectError {
    pend(ctx, datum, |ctx| {
        let bound = i64::try_from(bound).map_err(|_| ObjectError::Layout)?;
        let exclusive = make_cons(ctx, runtime, Word::fixnum(bound), Word::NIL)?;
        let list = HeapRootedWord::new(ctx, Word::NIL)?;
        list.set(make_cons(ctx, runtime, exclusive, list.get())?);
        list.set(make_cons(ctx, runtime, Word::fixnum(0), list.get())?);
        let integer = common_lisp_symbol(ctx, runtime, "INTEGER")?;
        make_cons(ctx, runtime, integer, list.get())
    })
}

fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn pend(
    ctx: &mut ThreadContext,
    datum: Word,
    expected_type: impl FnOnce(&mut ThreadContext) -> Result<Word, ObjectError>,
) -> ObjectError {
    let record = || -> Result<(), ObjectError> {
        let datum = HeapRootedWord::new(ctx, datum)?;
        let expected_type = expected_type(ctx)?;
        ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
            datum: datum.get(),
            expected_type,
        }));
        Ok(())
    };
    match record() {
        Ok(()) => ObjectError::TypeError,
        Err(error) => error,
    }
}
