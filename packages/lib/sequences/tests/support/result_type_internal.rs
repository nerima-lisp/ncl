use super::*;
use crate::tests_support::{Must, check, check_eq};

fn registered() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().must("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).must("register");
    (runtime, ctx)
}

/// Build `(names[0] names[1] ... . tail)`.
fn form(ctx: &mut ThreadContext, runtime: &Runtime, names: &[&str], tail: Word) -> Word {
    let form = HeapRootedWord::new(ctx, tail).must("root");
    for name in names.iter().rev() {
        let symbol = type_symbol(ctx, runtime, name).must("symbol");
        form.set(ncl_object::make_cons(ctx, runtime, symbol, form.get()).must("cons"));
    }
    form.get()
}

fn wrap(ctx: &mut ThreadContext, runtime: &Runtime, names: &[&str], operand: Word) -> Word {
    let operands = ncl_object::make_cons(ctx, runtime, operand, Word::NIL).must("operand");
    form(ctx, runtime, names, operands)
}

#[test]
fn dotted_specifiers_are_type_errors_at_every_depth() {
    let (runtime, mut ctx) = registered();
    for names in [
        &["OR"][..],
        &["AND"][..],
        &["CONS", "T"][..],
        &["ARRAY", "T"][..],
        &["VECTOR"][..],
    ] {
        let dotted = form(&mut ctx, &runtime, &["VECTOR"], Word::fixnum(5));
        let specifier = wrap(&mut ctx, &runtime, names, dotted);
        check_eq(
            parse(&mut ctx, &runtime, specifier),
            Err(ObjectError::TypeError),
        );
    }
    let dotted = form(&mut ctx, &runtime, &["VECTOR"], Word::fixnum(5));
    check_eq(
        ResultType::resolve(&mut ctx, &runtime, dotted),
        Err(ObjectError::TypeError),
    );
}

#[test]
fn and_types_keep_the_narrower_representation() {
    let (runtime, mut ctx) = registered();
    for names in [["AND", "STRING", "VECTOR"], ["AND", "VECTOR", "STRING"]] {
        let specifier = form(&mut ctx, &runtime, &names, Word::NIL);
        check_eq(
            parse(&mut ctx, &runtime, specifier),
            Ok(Some(ResultType::vector(
                ArrayElementType::Character,
                LengthRange::ANY,
            ))),
        );
    }
    for names in [["AND", "LIST", "VECTOR"], ["AND", "STRING", "BIT-VECTOR"]] {
        let specifier = form(&mut ctx, &runtime, &names, Word::NIL);
        check_eq(parse(&mut ctx, &runtime, specifier), Ok(None));
    }
}

#[test]
fn lengths_beyond_a_fixnum_are_layout_errors() {
    let (runtime, mut ctx) = registered();
    check_eq(
        length_error::<Word>(&mut ctx, &runtime, usize::MAX, &[LengthRange::ANY]),
        Err(ObjectError::Layout),
    );
    check_eq(
        length_error::<Word>(&mut ctx, &runtime, 0, &[LengthRange::exactly(usize::MAX)]),
        Err(ObjectError::Layout),
    );
}

#[test]
fn unregistered_contexts_cannot_signal_or_build_results() {
    let runtime = Runtime::new().must("runtime");
    let mut ctx = ThreadContext::new();
    let one = [Word::fixnum(1)];
    for (result_type, values) in [
        (ResultType::list(LengthRange::ANY), &one[..]),
        (ResultType::list(LengthRange::exactly(0)), &one[..]),
        (ResultType::list(LengthRange::exactly(1)), &one[..0]),
        (ResultType::list(LengthRange::exactly(2)), &one[..]),
        (
            ResultType::vector(ArrayElementType::T, LengthRange::ANY),
            &one[..],
        ),
    ] {
        check(result_type.build(&mut ctx, &runtime, values).is_err());
    }
    check(type_symbol(&mut ctx, &runtime, "UNINTERNED-RESULT-TYPE").is_err());
}
