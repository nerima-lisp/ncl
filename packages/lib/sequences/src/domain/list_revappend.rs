use ncl_object::{
    LispError, List, Local, ObjectError, Runtime, Scope, Sequence, ThreadContext, Word,
};

pub(super) const fn list_error(error: LispError) -> ObjectError {
    match error {
        LispError::Object(error) => error,
        LispError::TypeError { .. }
        | LispError::ProgramError(_)
        | LispError::ArithmeticError(_)
        | LispError::ControlError(_)
        | LispError::CellError(_)
        | LispError::PackageError(_)
        | LispError::StreamError(_)
        | LispError::EndOfFile
        | LispError::FileError(_)
        | LispError::Condition(_)
        | LispError::FormatError(_)
        | LispError::SimpleError { .. } => ObjectError::TypeError,
    }
}

pub fn revappend(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: List,
    tail: Word,
) -> Result<Word, LispError> {
    let mut scope = Scope::new(ctx);
    let _list = scope.root::<Word>(Local::from_word(super::list_word(list)));
    let tail = scope.root::<Word>(Local::from_word(tail));
    let reversed = super::reverse(scope.context_mut(), runtime, Sequence::List(list))?;
    let tail = scope.get(tail).as_word();
    super::nconc(scope.context_mut(), runtime, &[reversed, tail])
}

pub fn nreconc(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: List,
    tail: Word,
) -> Result<Word, LispError> {
    let reversed = super::nreverse(ctx, runtime, Sequence::List(list))?;
    super::nconc(ctx, runtime, &[reversed, tail])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, is_storage_error};
    use ncl_object::Cons;

    #[test]
    fn nreconc_preserves_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut registered = ThreadContext::new();
        registered.register(&runtime).must("register");
        let list = super::super::cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        check(is_storage_error(&nreconc(
            &mut unregistered,
            &runtime,
            List::Cons(Cons::from_word(list)),
            Word::NIL,
        )));
    }
}
