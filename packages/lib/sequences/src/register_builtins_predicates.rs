use super::super::{LIST, OBJECT, REST, register_adapted};
#[path = "register_builtins_destructive_sets.rs"]
mod destructive_sets;
use crate::domain::order_sets::{call_predicate, key};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, Handle, LambdaList, LispError, Local, MultipleValues,
    ObjectError, ObjectRef, ProgramError, Runtime, Scope, ThreadContext, Word, classify_object,
};

fn scope_cell<'ctx>(scope: &Scope<'ctx>, cons: Handle<'ctx>) -> Result<(Word, Word), ObjectError> {
    if !scope.get(cons).as_word().is_cons() {
        return Err(ObjectError::TypeError);
    }
    scope
        .car(cons)
        .map(Local::as_word)
        .and_then(|car| scope.cdr(cons).map(|cdr| (car, cdr.as_word())))
}

fn symbol_identity(ctx: &ThreadContext, name: Word) -> Result<(Word, String), ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, name) else {
        return Err(ObjectError::TypeError);
    };
    ncl_object::symbol_package(ctx, symbol).and_then(|package| {
        ncl_object::symbol_name(ctx, symbol)
            .and_then(|name| {
                ncl_object::string_length(ctx, name).and_then(|length| {
                    (0..length)
                        .map(|index| ncl_object::string_ref(ctx, name, index))
                        .collect::<Result<String, _>>()
                })
            })
            .map(|name| (package, name))
    })
}

const fn bad_keywords(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionsMode {
    Key,
    Test,
}

#[derive(Default)]
struct Options {
    key: Option<Word>,
    test: Option<Word>,
    test_not: Option<Word>,
}

fn parse_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    pairs: &[Word],
    mode: OptionsMode,
) -> Result<Options, ObjectError> {
    if !pairs.len().is_multiple_of(2) {
        return Err(bad_keywords(ctx));
    }
    let keyword_package = runtime.find_package(ctx, "KEYWORD");
    let mut options = Options::default();
    let mut allow_other = None;
    let mut unknown = false;
    for (name, value) in pairs.iter().step_by(2).zip(pairs.iter().skip(1).step_by(2)) {
        let (symbol_package, name) = symbol_identity(ctx, *name).inspect_err(|error| {
            let _pending = (*error == ObjectError::TypeError).then(|| bad_keywords(ctx));
        })?;
        if keyword_package == Some(symbol_package) && name == "KEY" && mode == OptionsMode::Key {
            options.key.get_or_insert(*value);
        } else if keyword_package == Some(symbol_package)
            && name == "TEST"
            && mode == OptionsMode::Test
        {
            options.test.get_or_insert(*value);
        } else if keyword_package == Some(symbol_package)
            && name == "TEST-NOT"
            && mode == OptionsMode::Test
        {
            options.test_not.get_or_insert(*value);
        } else if keyword_package == Some(symbol_package) && name == "ALLOW-OTHER-KEYS" {
            allow_other.get_or_insert(*value != Word::NIL);
        } else {
            unknown = true;
        }
    }
    if unknown && allow_other != Some(true) || options.test.is_some() && options.test_not.is_some()
    {
        return Err(bad_keywords(ctx));
    }
    Ok(options)
}

#[derive(Clone, Copy)]
enum Kind {
    Member,
    Assoc,
    Rassoc,
}

fn search(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    kind: Kind,
    negate: bool,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let locals = args
        .as_slice()
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let roots = scope.root_many::<Word>(&locals);
    let words = roots
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let [predicate, list, pairs @ ..] = words.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let key_fn = parse_options(scope.context_mut(), runtime, pairs, OptionsMode::Key)?
        .key
        .unwrap_or(Word::NIL);
    let predicate = scope.root::<Word>(Local::from_word(*predicate));
    let cursor = scope.root::<Word>(Local::from_word(*list));
    let key_fn = scope.root::<Word>(Local::from_word(key_fn));
    while scope.get(cursor).as_word() != Word::NIL {
        let (entry, next) = scope_cell(&scope, cursor)?;
        let entry = scope.root::<Word>(Local::from_word(entry));
        let next = scope.root::<Word>(Local::from_word(next));
        let word = scope.get(entry).as_word();
        if matches!(kind, Kind::Member) || word != Word::NIL {
            let candidate = match kind {
                Kind::Member => Ok(word),
                Kind::Assoc => scope_cell(&scope, entry).map(|(car, _)| car),
                Kind::Rassoc => scope_cell(&scope, entry).map(|(_, cdr)| cdr),
            };
            let key_fn = scope.get(key_fn).as_word();
            let matched = candidate
                .and_then(|candidate| key(scope.context_mut(), runtime, key_fn, candidate))
                .and_then(|candidate| {
                    let predicate = scope.get(predicate).as_word();
                    call_predicate(scope.context_mut(), runtime, predicate, &[candidate])
                })?
                != Word::NIL;
            if matched != negate {
                values.clear();
                return Ok(scope
                    .get(if matches!(kind, Kind::Member) {
                        cursor
                    } else {
                        entry
                    })
                    .as_word());
            }
        }
        let next = scope.get(next).as_word();
        scope.set(cursor, Local::from_word(next));
    }
    values.clear();
    Ok(Word::NIL)
}

fn tree_equal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let locals = args
        .as_slice()
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let roots = scope.root_many::<Word>(&locals);
    let words = roots
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let [left, right, pairs @ ..] = words.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let options = parse_options(scope.context_mut(), runtime, pairs, OptionsMode::Test)?;
    let left = scope.root::<Word>(Local::from_word(*left));
    let right = scope.root::<Word>(Local::from_word(*right));
    let test = options
        .test
        .map(|word| scope.root::<Word>(Local::from_word(word)));
    let test_not = options
        .test_not
        .map(|word| scope.root::<Word>(Local::from_word(word)));
    let mut pending = vec![(left, right)];
    let mut equal = true;
    while let Some((left, right)) = pending.pop() {
        let left_word = scope.get(left).as_word();
        let right_word = scope.get(right).as_word();
        if left_word.is_cons() && right_word.is_cons() {
            let ((left_head, left_tail), (right_head, right_tail)) = scope_cell(&scope, left)
                .and_then(|left| scope_cell(&scope, right).map(|right| (left, right)))?;
            let left_head = scope.root::<Word>(Local::from_word(left_head));
            let left_tail = scope.root::<Word>(Local::from_word(left_tail));
            let right_head = scope.root::<Word>(Local::from_word(right_head));
            let right_tail = scope.root::<Word>(Local::from_word(right_tail));
            pending.push((left_tail, right_tail));
            pending.push((left_head, right_head));
        } else if left_word.is_cons() || right_word.is_cons() {
            equal = false;
            break;
        } else {
            let matched = match test
                .map(|test| (test, true))
                .or_else(|| test_not.map(|test| (test, false)))
            {
                Some((handle, expected)) => {
                    let function = scope.get(handle).as_word();
                    let result = call_predicate(
                        scope.context_mut(),
                        runtime,
                        function,
                        &[left_word, right_word],
                    )?;
                    (result != Word::NIL) == expected
                }
                None => ncl_lib_numbers::eql_words(scope.context(), left_word, right_word),
            };
            if !matched {
                equal = false;
                break;
            }
        }
    }
    values.clear();
    Ok(if equal { Word::TRUE } else { Word::NIL })
}

macro_rules! entry {
    ($name:ident, $kind:expr, $negate:expr) => {
        fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            search(ctx, runtime, args, values, $kind, $negate)
        }
    };
}

entry!(member_if, Kind::Member, false);
entry!(member_if_not, Kind::Member, true);
entry!(assoc_if, Kind::Assoc, false);
entry!(assoc_if_not, Kind::Assoc, true);
entry!(rassoc_if, Kind::Rassoc, false);
entry!(rassoc_if_not, Kind::Rassoc, true);

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(&[OBJECT, LIST], REST),
        convention: BuiltinConvention::Adapted,
    };
    [
        ("MEMBER-IF", member_if as ncl_object::RustBuiltin),
        ("MEMBER-IF-NOT", member_if_not),
        ("ASSOC-IF", assoc_if),
        ("ASSOC-IF-NOT", assoc_if_not),
        ("RASSOC-IF", rassoc_if),
        ("RASSOC-IF-NOT", rassoc_if_not),
    ]
    .into_iter()
    .try_for_each(|(name, function)| register_adapted(runtime, ctx, name, descriptor, function))
    .and_then(|()| {
        register_adapted(
            runtime,
            ctx,
            "TREE-EQUAL",
            Builtin {
                lambda_list: LambdaList::with_rest(&[OBJECT, OBJECT], REST),
                convention: BuiltinConvention::Adapted,
            },
            tree_equal,
        )
    })
    .and_then(|()| destructive_sets::register(runtime, ctx))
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

    fn function(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
        crate::register(runtime).must("builtins");
        runtime.function(ctx, "COMMON-LISP", name).must(name)
    }

    #[test]
    fn tree_equal_clears_values_and_propagates_storage_errors() {
        let (runtime, mut registered) = registered();
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        check_eq(
            tree_equal(
                &mut registered,
                &runtime,
                &BuiltinArgs::new(&[Word::fixnum(1), Word::fixnum(1)]),
                &mut values,
            ),
            Ok(Word::TRUE),
        );
        check(!values.is_explicit());
        let list =
            ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        check(is_storage_error(&tree_equal(
            &mut unregistered,
            &runtime,
            &BuiltinArgs::new(&[list, list]),
            &mut values,
        )));
    }

    #[test]
    fn search_clears_multiple_values_for_empty_list() {
        let (runtime, mut ctx) = registered();
        let predicate = function(&runtime, &mut ctx, "LISTP");
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        check_eq(
            member_if(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[predicate, Word::NIL]),
                &mut values,
            ),
            Ok(Word::NIL),
        );
        check(!values.is_explicit());
        check(values.is_empty());
    }

    #[test]
    fn search_propagates_storage_errors() {
        let (runtime, mut registered) = registered();
        let list =
            ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        let mut values = MultipleValues::new();
        check(is_storage_error(&member_if(
            &mut unregistered,
            &runtime,
            &BuiltinArgs::new(&[Word::NIL, list]),
            &mut values,
        )));
    }

    #[test]
    fn search_and_tree_equal_reject_missing_required_arguments() {
        let (runtime, mut ctx) = registered();
        let mut values = MultipleValues::new();
        let empty = BuiltinArgs::new(&[]);
        check_eq(
            member_if(&mut ctx, &runtime, &empty, &mut values),
            Err(ObjectError::TypeError),
        );
        check_eq(
            tree_equal(&mut ctx, &runtime, &empty, &mut values),
            Err(ObjectError::TypeError),
        );
    }

    #[test]
    fn search_rejects_improper_lists_and_atomic_alist_entries() {
        let (runtime, mut ctx) = registered();
        let predicate = function(&runtime, &mut ctx, "LISTP");
        let atom_entry =
            crate::domain::list_from(&mut ctx, &runtime, &[Word::fixnum(1)]).must("alist");
        let mut values = MultipleValues::new();
        check_eq(
            member_if(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[predicate, Word::fixnum(5)]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
        check_eq(
            assoc_if(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[predicate, atom_entry]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
    }

    #[test]
    fn search_propagates_predicate_errors() {
        let (runtime, mut ctx) = registered();
        let car = function(&runtime, &mut ctx, "CAR");
        let numbers = crate::domain::list_from(&mut ctx, &runtime, &[Word::fixnum(1)]).must("list");
        let mut values = MultipleValues::new();
        check_eq(
            member_if(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[car, numbers]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
    }
}
