use super::super::super::{LIST, REST, register_adapted};
use crate::domain::{
    list_destructive_sets::{self, SetKind},
    order_sets::Options,
    selection::{SelectionOptionMode, parse_options_with_minimum},
};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, LambdaList, LispError, Local, MultipleValues,
    ObjectError, ProgramError, Runtime, Scope, ThreadContext, Word,
};

fn entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    kind: SetKind,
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
    let parsed = parse_options_with_minimum(
        scope.context_mut(),
        runtime,
        &words,
        2,
        SelectionOptionMode::Tree,
    );
    let (positional, options) = match parsed {
        Ok(parsed) => parsed,
        Err(ObjectError::TypeError) => {
            scope
                .context_mut()
                .set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
            return Err(ObjectError::TypeError);
        }
        Err(error) => return Err(error),
    };
    let [first, second] = positional.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let options = Options {
        key: options.selection.key.unwrap_or(Word::NIL),
        test: options.selection.test.unwrap_or(Word::NIL),
        test_not: options.selection.test_not.unwrap_or(Word::NIL),
    };
    let result =
        list_destructive_sets::apply(scope.context_mut(), runtime, *first, *second, options, kind)?;
    values.clear();
    Ok(result)
}

macro_rules! entry {
    ($name:ident, $kind:expr) => {
        fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            entry(ctx, runtime, args, values, $kind)
        }
    };
}

entry!(nintersection, SetKind::Intersection);
entry!(nset_difference, SetKind::Difference);
entry!(nunion, SetKind::Union);
entry!(nset_exclusive_or, SetKind::ExclusiveOr);

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(&[LIST, LIST], REST),
        convention: BuiltinConvention::Adapted,
    };
    for (name, function) in [
        ("NINTERSECTION", nintersection as ncl_object::RustBuiltin),
        ("NSET-DIFFERENCE", nset_difference),
        ("NUNION", nunion),
        ("NSET-EXCLUSIVE-OR", nset_exclusive_or),
    ] {
        register_adapted(runtime, ctx, name, descriptor, function)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destructive_sets_clear_previous_multiple_values() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        assert_eq!(
            nunion(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL, Word::NIL]),
                &mut values
            ),
            Ok(Word::NIL)
        );
        assert!(!values.is_explicit());
        assert!(values.is_empty());
    }
}
