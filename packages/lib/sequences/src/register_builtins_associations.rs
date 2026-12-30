use super::super::{
    LIST, OBJECT, ONE_OBJECT, TWO_OBJECTS, acons_builtin, copy_alist_builtin, direct_descriptor,
    getf_builtin, register_adapted, register_direct,
};
use crate::domain::{list_argument, type_error};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, Handle, LambdaList, Local, MultipleValues,
    ObjectError, ObjectType, Runtime, Scope, ThreadContext, Word,
};

fn cell(ctx: &mut ThreadContext, cons: Word) -> Result<(Word, Word), ObjectError> {
    if !cons.is_cons() {
        return type_error(ctx, cons, ObjectType::Cons);
    }
    ncl_object::car(ctx, cons).and_then(|car| ncl_object::cdr(ctx, cons).map(|cdr| (car, cdr)))
}

fn scope_cell<'ctx>(scope: &Scope<'ctx>, cons: Handle<'ctx>) -> Result<(Word, Word), ObjectError> {
    scope
        .car(cons)
        .map(Local::as_word)
        .and_then(|car| scope.cdr(cons).map(|cdr| (car, cdr.as_word())))
}

fn get_properties(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut plist = args.required(0)?;
    let indicators = args.required(1)?;
    while plist != Word::NIL {
        let (indicator, value_cell) = cell(ctx, plist)?;
        let (value, rest) = cell(ctx, value_cell)?;
        let mut cursor = indicators;
        while cursor != Word::NIL {
            let (candidate, next) = cell(ctx, cursor)?;
            if indicator == candidate {
                values.set(&[indicator, value, plist]);
                return Ok(indicator);
            }
            cursor = next;
        }
        plist = rest;
    }
    values.set(&[Word::NIL, Word::NIL, Word::NIL]);
    Ok(Word::NIL)
}

fn pairlis(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let keys = args.required(0)?;
    let data = args.required(1)?;
    let alist = args.get(2).unwrap_or(Word::NIL);
    list_argument(ctx, keys)?;
    list_argument(ctx, data)?;
    list_argument(ctx, alist)?;
    let mut scope = Scope::new(ctx);
    let key_checkpoint = scope.root::<Word>(Local::from_word(keys));
    let data_checkpoint = scope.root::<Word>(Local::from_word(data));
    let keys = scope.root::<Word>(Local::from_word(keys));
    let data = scope.root::<Word>(Local::from_word(data));
    let mut distance = 0_usize;
    let mut power = 1_usize;
    let mut result = scope.root::<Word>(Local::from_word(alist));
    loop {
        let key_list = scope.get(keys).as_word();
        let data_list = scope.get(data).as_word();
        if key_list == Word::NIL && data_list == Word::NIL {
            values.clear();
            return Ok(scope.get(result).as_word());
        }
        if !key_list.is_cons() || !data_list.is_cons() {
            let atom = if key_list.is_cons() {
                data_list
            } else {
                key_list
            };
            return type_error(scope.context_mut(), atom, ObjectType::Cons);
        }
        let ((key, next_keys), (datum, next_data)) =
            scope_cell(&scope, keys).and_then(|k| scope_cell(&scope, data).map(|d| (k, d)))?;
        let key = scope.root::<Word>(Local::from_word(key));
        let datum = scope.root::<Word>(Local::from_word(datum));
        let next_keys = scope.root::<Word>(Local::from_word(next_keys));
        let next_data = scope.root::<Word>(Local::from_word(next_data));
        result = scope
            .make_cons(runtime, key, datum)
            .and_then(|pair| scope.make_cons(runtime, pair, result))?;
        let advanced = scope.get(next_keys).as_word();
        scope.set(keys, Local::from_word(advanced));
        let advanced = scope.get(next_data).as_word();
        scope.set(data, Local::from_word(advanced));
        distance += 1;
        let key_word = scope.get(keys).as_word();
        let data_word = scope.get(data).as_word();
        if (key_word.is_cons() && key_word == scope.get(key_checkpoint).as_word())
            || (data_word.is_cons() && data_word == scope.get(data_checkpoint).as_word())
        {
            return Err(ObjectError::TypeError);
        }
        if distance == power {
            scope.set(key_checkpoint, Local::from_word(key_word));
            scope.set(data_checkpoint, Local::from_word(data_word));
            distance = 0;
            power = power.saturating_mul(2);
        }
    }
}

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_direct(
        runtime,
        ctx,
        "ACONS",
        direct_descriptor(&[OBJECT, OBJECT, OBJECT]),
        acons_builtin,
    )
    .and_then(|()| {
        register_direct(
            runtime,
            ctx,
            "COPY-ALIST",
            direct_descriptor(&[LIST]),
            copy_alist_builtin,
        )
    })
    .and_then(|()| {
        register_direct(
            runtime,
            ctx,
            "GET-PROPERTIES",
            direct_descriptor(&[LIST, LIST]),
            get_properties,
        )
    })
    .and_then(|()| {
        register_adapted(
            runtime,
            ctx,
            "GETF",
            Builtin {
                lambda_list: LambdaList::with_optional(TWO_OBJECTS, ONE_OBJECT),
                convention: BuiltinConvention::Adapted,
            },
            getf_builtin,
        )
    })
    .and_then(|()| {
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, check_eq, is_storage_error};

    fn registered() -> (Runtime, ThreadContext) {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        (runtime, ctx)
    }

    fn list(ctx: &mut ThreadContext, runtime: &Runtime, items: &[Word]) -> Word {
        crate::domain::list_from(ctx, runtime, items).must("list")
    }

    #[test]
    fn get_properties_returns_three_values_and_original_tail() {
        let (runtime, mut ctx) = registered();
        let mut plist = list(
            &mut ctx,
            &runtime,
            &[
                Word::fixnum(1),
                Word::fixnum(2),
                Word::fixnum(3),
                Word::fixnum(4),
            ],
        );
        let plist_root = ncl_object::push_root(&mut ctx, &mut plist);
        let indicators = list(&mut ctx, &runtime, &[Word::fixnum(3)]);
        let tail = ncl_object::cdr(&ctx, plist).must("cdr");
        let tail = ncl_object::cdr(&ctx, tail).must("cdr");
        let mut values = MultipleValues::new();
        check_eq(
            get_properties(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[plist, indicators]),
                &mut values,
            ),
            Ok(Word::fixnum(3)),
        );
        check(values.is_explicit());
        check_eq(values.as_slice(), &[Word::fixnum(3), Word::fixnum(4), tail]);
        check_eq(
            get_properties(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[plist, Word::NIL]),
                &mut values,
            ),
            Ok(Word::NIL),
        );
        check_eq(values.as_slice(), &[Word::NIL, Word::NIL, Word::NIL]);
        check(ncl_object::pop_root(&mut ctx, plist_root));
    }

    #[test]
    fn get_properties_rejects_malformed_arguments() {
        let (runtime, mut ctx) = registered();
        let odd = list(&mut ctx, &runtime, &[Word::fixnum(1)]);
        let mut values = MultipleValues::new();
        let mut call = |args: &[Word]| {
            get_properties(&mut ctx, &runtime, &BuiltinArgs::new(args), &mut values)
        };
        check_eq(call(&[]), Err(ObjectError::TypeError));
        check_eq(call(&[Word::NIL]), Err(ObjectError::TypeError));
        check_eq(
            call(&[Word::fixnum(1), Word::NIL]),
            Err(ObjectError::TypeError),
        );
        check_eq(call(&[odd, Word::NIL]), Err(ObjectError::TypeError));
    }

    #[test]
    fn get_properties_rejects_improper_indicator_list() {
        let (runtime, mut ctx) = registered();
        let plist = list(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)]);
        let mut values = MultipleValues::new();
        check_eq(
            get_properties(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[plist, Word::fixnum(5)]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
    }

    #[test]
    fn get_properties_propagates_storage_errors() {
        let (runtime, mut registered) = registered();
        let list =
            ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        let mut values = MultipleValues::new();
        check(is_storage_error(&get_properties(
            &mut unregistered,
            &runtime,
            &BuiltinArgs::new(&[list, Word::NIL]),
            &mut values,
        )));
    }

    #[test]
    fn pairlis_rejects_wrong_arity_and_preserves_storage_errors() {
        let (runtime, mut registered) = registered();
        let list =
            ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        let mut values = MultipleValues::new();
        let mut call = |args: &[Word]| {
            pairlis(
                &mut unregistered,
                &runtime,
                &BuiltinArgs::new(args),
                &mut values,
            )
        };
        check_eq(call(&[]), Err(ObjectError::TypeError));
        check_eq(call(&[Word::NIL]), Err(ObjectError::TypeError));
        check_eq(
            call(&[Word::NIL, Word::NIL, Word::fixnum(1)]),
            Err(ObjectError::TypeError),
        );
        check(is_storage_error(&call(&[list, list])));
    }

    #[test]
    fn pairlis_rejects_unequal_lengths() {
        let (runtime, mut ctx) = registered();
        let one = list(&mut ctx, &runtime, &[Word::fixnum(1)]);
        let mut values = MultipleValues::new();
        check_eq(
            pairlis(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[one, Word::NIL]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
    }

    #[test]
    fn pairlis_clears_previous_multiple_values() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        check_eq(
            pairlis(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL]),
                &mut values,
            ),
            Ok(Word::NIL),
        );
        check(!values.is_explicit());
        check(values.is_empty());
    }
}
