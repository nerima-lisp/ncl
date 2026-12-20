use ncl_object::{
    Handle, List, Local, ObjectError, ObjectRef, Runtime, Scope, Sequence, ThreadContext, Word,
    classify_object,
};

pub fn sequence_value(ctx: &ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    if word == Word::NIL {
        return Ok(Sequence::List(List::Nil));
    }
    if word.is_cons() {
        return Ok(Sequence::List(List::Cons(ncl_object::Cons::from_word(
            word,
        ))));
    }
    match classify_object(ctx, word) {
        ObjectRef::String(value) => {
            Ok(Sequence::String(ncl_object::StringObject::from_word(value)))
        }
        ObjectRef::SimpleVector(value) => {
            Ok(Sequence::Vector(ncl_object::SimpleVector::from_word(value)))
        }
        _ => Err(ObjectError::TypeError),
    }
}

pub fn list_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let result = list_from_scope(&mut scope, runtime, values)?;
    Ok(scope.get(result).as_word())
}

pub fn list_from_scope<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Handle<'ctx>, ObjectError> {
    list_from_scope_with_tail(scope, runtime, values, Word::NIL)
}

pub fn list_from_with_tail(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
    tail: Word,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let result = list_from_scope_with_tail(&mut scope, runtime, values, tail)?;
    Ok(scope.get(result).as_word())
}

fn list_from_scope_with_tail<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    values: &[Word],
    tail: Word,
) -> Result<Handle<'ctx>, ObjectError> {
    let locals = values
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let handles = scope.root_many(&locals);
    let mut result = scope.root(Local::from_word(tail));
    for value in handles.iter().rev() {
        result = scope.make_cons(runtime, *value, result)?;
    }
    Ok(result)
}

pub mod copy_seq;
pub mod equality;
pub mod filter;
pub mod higher_order;
pub mod list;
pub mod list_copy_alist;
pub mod list_destructive_sets;
pub mod list_ldiff;
pub mod list_substitution;
pub mod list_tailp;
pub mod order_sets;
pub mod selection;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_from_with_tail_handles_empty_values_and_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut unregistered = ThreadContext::new();
        assert_eq!(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::fixnum(42)),
            Ok(Word::fixnum(42))
        );
        assert_eq!(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::NIL),
            Ok(Word::NIL)
        );
        assert!(matches!(
            list_from_with_tail(
                &mut unregistered,
                &runtime,
                &[Word::fixnum(1)],
                Word::fixnum(42)
            ),
            Err(ObjectError::Storage(_))
        ));
    }
}
