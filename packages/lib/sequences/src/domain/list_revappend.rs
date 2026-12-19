use ncl_object::{LispError, List, Local, Runtime, Scope, Sequence, ThreadContext, Word};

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
