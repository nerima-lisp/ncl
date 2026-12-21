use super::super::super::{LIST, REST, register_adapted, register_extra::parse_order_set_options};
use crate::domain::list_destructive_sets::{self, SetKind};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, LambdaList, Local, MultipleValues, ObjectError,
    Runtime, Scope, ThreadContext, Word,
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
    let (positional, options) = parse_order_set_options(scope.context_mut(), runtime, &words)?;
    let [first, second] = positional.as_slice() else {
        return Err(ObjectError::TypeError);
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
    [
        ("NINTERSECTION", nintersection as ncl_object::RustBuiltin),
        ("NSET-DIFFERENCE", nset_difference),
        ("NUNION", nunion),
        ("NSET-EXCLUSIVE-OR", nset_exclusive_or),
    ]
    .into_iter()
    .try_for_each(|(name, function)| register_adapted(runtime, ctx, name, descriptor, function))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, check_eq};

    #[test]
    fn destructive_sets_clear_previous_multiple_values() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        let mut values = MultipleValues::new();
        values.set(&[Word::fixnum(1), Word::fixnum(2)]);
        check_eq(
            nunion(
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

    #[test]
    fn destructive_sets_reject_malformed_arguments() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        let mut values = MultipleValues::new();
        check_eq(
            nunion(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[Word::NIL]),
                &mut values,
            ),
            Err(ObjectError::TypeError),
        );
    }
}
