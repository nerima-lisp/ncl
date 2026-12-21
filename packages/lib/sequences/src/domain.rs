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
        ObjectRef::SpecializedArray(value) | ObjectRef::Array(value) => {
            ncl_arrays::array_element_type(ctx, value).and_then(|element_type| {
                if element_type != ncl_object::ArrayElementType::Bit {
                    return Err(ObjectError::TypeError);
                }
                ncl_object::array_dimensions(ctx, value).and_then(|dimensions| {
                    if dimensions.len() == 1 {
                        Ok(Sequence::BitVector(value))
                    } else {
                        Err(ObjectError::TypeError)
                    }
                })
            })
        }
        _ => Err(ObjectError::TypeError),
    }
}

fn bit_values(ctx: &ThreadContext, word: Word) -> Result<Vec<Word>, ObjectError> {
    ncl_object::array_dimensions(ctx, word)
        .and_then(|dimensions| {
            let dimension = || dimensions.first().copied().ok_or(ObjectError::TypeError);
            if matches!(classify_object(ctx, word), ObjectRef::Array(_)) {
                ncl_arrays::array_has_fill_pointer_p(ctx, word).and_then(|has_fill_pointer| {
                    if has_fill_pointer {
                        ncl_arrays::fill_pointer(ctx, word)
                    } else {
                        dimension()
                    }
                })
            } else {
                dimension()
            }
        })
        .and_then(|length| {
            (0..length)
                .map(|index| ncl_arrays::array_row_major_ref(ctx, word, index))
                .collect()
        })
}

fn make_bits(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    ncl_object::make_specialized_array(ctx, runtime, ncl_object::ArrayElementType::Bit, values)
}

pub fn make_text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let chars = values
        .iter()
        .map(|value| {
            value
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<Vec<_>, _>>()?;
    ncl_object::make_string(ctx, runtime, &chars)
}

pub fn list_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    list_from_scope(&mut scope, runtime, values).map(|result| scope.get(result).as_word())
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
    list_from_scope_with_tail(&mut scope, runtime, values, tail)
        .map(|result| scope.get(result).as_word())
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
    let result = scope.root(Local::from_word(tail));
    handles.iter().rev().try_fold(result, |result, value| {
        scope.make_cons(runtime, *value, result)
    })
}

pub fn cell(ctx: &ThreadContext, cons: Word) -> Result<(Word, Word), ObjectError> {
    ncl_object::car(ctx, cons).and_then(|car| ncl_object::cdr(ctx, cons).map(|cdr| (car, cdr)))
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
    use crate::tests_support::{Must, check, check_eq, is_storage_error};

    #[test]
    fn list_from_with_tail_handles_empty_values_and_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut unregistered = ThreadContext::new();
        check_eq(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::fixnum(42)),
            Ok(Word::fixnum(42)),
        );
        check_eq(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::NIL),
            Ok(Word::NIL),
        );
        check(is_storage_error(&list_from_with_tail(
            &mut unregistered,
            &runtime,
            &[Word::fixnum(1)],
            Word::fixnum(42),
        )));
    }

    #[test]
    fn cell_reads_both_halves_and_rejects_atoms() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        let cons = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
            .must("cons");
        check_eq(cell(&ctx, cons), Ok((Word::fixnum(1), Word::fixnum(2))));
        check_eq(cell(&ctx, Word::fixnum(1)), Err(ObjectError::TypeError));
    }
}
