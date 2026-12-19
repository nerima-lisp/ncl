use super::super::{LIST, OBJECT, REST, register_adapted};
use crate::domain::order_sets::{call_predicate, key};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, LambdaList, LispError, Local, MultipleValues,
    ObjectError, ObjectRef, ProgramError, Runtime, Scope, ThreadContext, Word, classify_object,
};

fn bad_keywords(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

fn parse_key(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    pairs: &[Word],
) -> Result<Word, ObjectError> {
    if !pairs.len().is_multiple_of(2) {
        return Err(bad_keywords(ctx));
    }
    let keyword_package = runtime.find_package(ctx, "KEYWORD");
    let mut key = None;
    let mut allow_other = None;
    let mut unknown = false;
    for [name, value] in pairs.as_chunks::<2>().0 {
        let ObjectRef::Symbol(symbol) = classify_object(ctx, *name) else {
            return Err(bad_keywords(ctx));
        };
        let symbol_package = ncl_object::symbol_package(ctx, symbol)?;
        let name = ncl_object::symbol_name(ctx, symbol)?;
        let name = (0..ncl_object::string_length(ctx, name)?)
            .map(|i| ncl_object::string_ref(ctx, name, i))
            .collect::<Result<String, _>>()?;
        if keyword_package == Some(symbol_package) && name == "KEY" {
            key.get_or_insert(*value);
        } else if keyword_package == Some(symbol_package) && name == "ALLOW-OTHER-KEYS" {
            allow_other.get_or_insert(*value != Word::NIL);
        } else {
            unknown = true;
        }
    }
    if unknown && allow_other != Some(true) {
        return Err(bad_keywords(ctx));
    }
    Ok(key.unwrap_or(Word::NIL))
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
    let key_fn = parse_key(scope.context_mut(), runtime, pairs)?;
    let predicate = scope.root::<Word>(Local::from_word(*predicate));
    let cursor = scope.root::<Word>(Local::from_word(*list));
    let key_fn = scope.root::<Word>(Local::from_word(key_fn));
    while scope.get(cursor).as_word() != Word::NIL {
        if !scope.get(cursor).as_word().is_cons() {
            return Err(ObjectError::TypeError);
        }
        let entry = scope.car(cursor)?.as_word();
        let entry = scope.root::<Word>(Local::from_word(entry));
        let word = scope.get(entry).as_word();
        if matches!(kind, Kind::Member) || word != Word::NIL {
            let candidate = match kind {
                Kind::Member => word,
                Kind::Assoc | Kind::Rassoc if !word.is_cons() => {
                    return Err(ObjectError::TypeError);
                }
                Kind::Assoc => scope.car(entry)?.as_word(),
                Kind::Rassoc => scope.cdr(entry)?.as_word(),
            };
            let key_fn = scope.get(key_fn).as_word();
            let candidate = key(scope.context_mut(), runtime, key_fn, candidate)?;
            let predicate = scope.get(predicate).as_word();
            let matched =
                call_predicate(scope.context_mut(), runtime, predicate, &[candidate])? != Word::NIL;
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
        let next = scope.cdr(cursor)?.as_word();
        scope.set(cursor, Local::from_word(next));
    }
    values.clear();
    Ok(Word::NIL)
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
    for (name, function) in [
        ("MEMBER-IF", member_if as ncl_object::RustBuiltin),
        ("MEMBER-IF-NOT", member_if_not),
        ("ASSOC-IF", assoc_if),
        ("ASSOC-IF-NOT", assoc_if_not),
        ("RASSOC-IF", rassoc_if),
        ("RASSOC-IF-NOT", rassoc_if_not),
    ] {
        register_adapted(runtime, ctx, name, descriptor, function)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_clears_multiple_values_for_empty_list() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        crate::register(&runtime).unwrap_or_else(|error| panic!("builtins: {error:?}"));
        let predicate = runtime
            .function(&mut ctx, "COMMON-LISP", "LISTP")
            .unwrap_or_else(|| panic!("missing LISTP"));
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        assert_eq!(
            member_if(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[predicate, Word::NIL]),
                &mut values
            ),
            Ok(Word::NIL)
        );
        assert!(!values.is_explicit());
        assert!(values.is_empty());
    }

    #[test]
    fn search_propagates_storage_errors() {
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
            member_if(
                &mut unregistered,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, list]),
                &mut values
            ),
            Err(ObjectError::Storage(_))
        ));
    }
}
