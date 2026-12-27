use super::list_argument;
use super::order_sets::{Options, matches};
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub enum SetKind {
    Intersection,
    Difference,
    Union,
    ExclusiveOr,
}

struct RootedOptions<'scope> {
    key: Handle<'scope>,
    test: Handle<'scope>,
    test_not: Handle<'scope>,
}

fn scope_car<'scope>(scope: &Scope<'scope>, cons: Handle<'scope>) -> Result<Word, ObjectError> {
    scope.car(cons).map(Local::as_word)
}

fn nodes<'scope>(
    scope: &mut Scope<'scope>,
    mut cursor: Handle<'scope>,
) -> Result<Vec<Handle<'scope>>, ObjectError> {
    let mut result = Vec::new();
    while scope.get(cursor).as_word() != Word::NIL {
        let tail = scope.get(cursor).as_word();
        list_argument(scope.context_mut(), tail)?;
        result.push(cursor);
        let next = scope.cdr(cursor)?.as_word();
        cursor = scope.root::<Word>(Local::from_word(next));
    }
    Ok(result)
}

fn matches_any<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    item: Handle<'scope>,
    candidates: &[Handle<'scope>],
    options: &RootedOptions<'scope>,
    reversed: bool,
) -> Result<bool, ObjectError> {
    for candidate in candidates {
        let matched = scope_car(scope, item)
            .and_then(|item| scope_car(scope, *candidate).map(|candidate| (item, candidate)))
            .and_then(|(item, candidate)| {
                let (left, right) = if reversed {
                    (candidate, item)
                } else {
                    (item, candidate)
                };
                let options = Options {
                    key: scope.get(options.key).as_word(),
                    test: scope.get(options.test).as_word(),
                    test_not: scope.get(options.test_not).as_word(),
                };
                matches(scope.context_mut(), runtime, left, right, options)
            })?;
        if matched {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn apply(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    options: Options,
    kind: SetKind,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let first = scope.root::<Word>(Local::from_word(first));
    let second = scope.root::<Word>(Local::from_word(second));
    let options = RootedOptions {
        key: scope.root::<Word>(Local::from_word(options.key)),
        test: scope.root::<Word>(Local::from_word(options.test)),
        test_not: scope.root::<Word>(Local::from_word(options.test_not)),
    };
    let (first, second) = nodes(&mut scope, first)
        .and_then(|first| nodes(&mut scope, second).map(|second| (first, second)))?;
    let keep_found = matches!(kind, SetKind::Intersection);
    let mut passes = vec![(&first, &second, false)];
    if matches!(kind, SetKind::ExclusiveOr) {
        passes.push((&second, &first, true));
    }
    let mut selected = Vec::new();
    for (items, others, reversed) in passes {
        for item in items {
            let found = matches_any(&mut scope, runtime, *item, others, &options, reversed)?;
            if found == keep_found {
                selected.push(*item);
            }
        }
    }
    if matches!(kind, SetKind::Union) {
        selected.extend(second.iter().copied());
    }
    let preserve_second = matches!(kind, SetKind::Intersection | SetKind::Difference);
    let protected = if preserve_second {
        second
            .iter()
            .map(|node| scope.get(*node).as_word())
            .collect::<HashSet<_>>()
    } else {
        HashSet::new()
    };
    let mut seen = HashSet::with_capacity(selected.len());
    let copy_flags = selected
        .iter()
        .map(|node| {
            let word = scope.get(*node).as_word();
            !seen.insert(word) || protected.contains(&word)
        })
        .collect::<Vec<_>>();
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let mut result = Vec::with_capacity(selected.len());
    for (node, copy) in selected.iter().zip(copy_flags) {
        let handle = if copy {
            scope_car(&scope, *node).and_then(|value| {
                let value = scope.root::<Word>(Local::from_word(value));
                scope.make_cons(runtime, value, nil)
            })?
        } else {
            *node
        };
        result.push(handle);
    }
    let mut iter = result.iter().peekable();
    while let Some(node) = iter.next() {
        let next = iter
            .peek()
            .map_or(Word::NIL, |next| scope.get(**next).as_word());
        let node = scope.get(*node).as_word();
        ncl_object::rplacd(scope.context_mut(), node, next)?;
    }
    Ok(result
        .first()
        .map_or(Word::NIL, |node| scope.get(*node).as_word()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, check_eq, is_storage_error};

    #[test]
    fn destructive_sets_propagate_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut registered = ThreadContext::new();
        registered.register(&runtime).must("register");
        let list =
            ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        check(is_storage_error(&apply(
            &mut unregistered,
            &runtime,
            list,
            Word::NIL,
            Options::default(),
            SetKind::Union,
        )));
    }

    #[test]
    fn destructive_sets_propagate_key_errors_for_every_kind() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        crate::register(&runtime, &mut ctx).must("builtins");
        let car = runtime.function(&mut ctx, "COMMON-LISP", "CAR").must("CAR");
        let first = crate::domain::list_from(&mut ctx, &runtime, &[Word::fixnum(1)]).must("first");
        for kind in [
            SetKind::Intersection,
            SetKind::Difference,
            SetKind::Union,
            SetKind::ExclusiveOr,
        ] {
            let second =
                crate::domain::list_from(&mut ctx, &runtime, &[Word::fixnum(2)]).must("second");
            let options = Options {
                key: car,
                ..Options::default()
            };
            check_eq(
                apply(&mut ctx, &runtime, first, second, options, kind),
                Err(ObjectError::TypeError),
            );
        }
    }
}
