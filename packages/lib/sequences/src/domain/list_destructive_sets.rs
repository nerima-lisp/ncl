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

fn nodes<'scope>(
    scope: &mut Scope<'scope>,
    mut cursor: Handle<'scope>,
) -> Result<Vec<Handle<'scope>>, ObjectError> {
    let mut result = Vec::new();
    while scope.get(cursor).as_word() != Word::NIL {
        if !scope.get(cursor).as_word().is_cons() {
            return Err(ObjectError::TypeError);
        }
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
        let item = scope.car(item)?.as_word();
        let candidate = scope.car(*candidate)?.as_word();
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
        if matches(scope.context_mut(), runtime, left, right, options)? {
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
    let values = [first, second, options.key, options.test, options.test_not].map(Local::from_word);
    let roots = scope.root_many::<Word>(&values);
    let [first, second, key, test, test_not] = roots.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let options = RootedOptions {
        key: *key,
        test: *test,
        test_not: *test_not,
    };
    let first = nodes(&mut scope, *first)?;
    let second = nodes(&mut scope, *second)?;
    let mut selected = Vec::new();
    for item in &first {
        let found = matches_any(&mut scope, runtime, *item, &second, &options, false)?;
        if match kind {
            SetKind::Intersection => found,
            SetKind::Difference | SetKind::Union | SetKind::ExclusiveOr => !found,
        } {
            selected.push(*item);
        }
    }
    if matches!(kind, SetKind::Union) {
        selected.extend(second.iter().copied());
    } else if matches!(kind, SetKind::ExclusiveOr) {
        for item in &second {
            if !matches_any(&mut scope, runtime, *item, &first, &options, true)? {
                selected.push(*item);
            }
        }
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
        if copy {
            let value = scope.car(*node)?.as_word();
            let value = scope.root::<Word>(Local::from_word(value));
            result.push(scope.make_cons(runtime, value, nil)?);
        } else {
            result.push(*node);
        }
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

    #[test]
    fn destructive_sets_propagate_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let mut unregistered = ThreadContext::new();
        assert!(matches!(
            apply(
                &mut unregistered,
                &runtime,
                list,
                Word::NIL,
                Options::default(),
                SetKind::Union
            ),
            Err(ObjectError::Storage(_))
        ));
    }
}
