#![expect(
    clippy::unwrap_used,
    reason = "tests assert on the condition data of numeric type errors"
)]
//! Numeric builtins name the offending argument and the expected type.

use ncl_conditions::ConditionIdentifier;
use ncl_object::{
    FunctionObject, Instance, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    make_double, make_ratio, slot_ref,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function =
        FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
    let package = runtime.ensure_package(ctx, "COMMON-LISP").unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

/// Call `name`, require a type error, and return its datum and expected type.
fn type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> (Word, Word) {
    assert_eq!(
        call(runtime, ctx, name, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    let condition = ctx.take_pending_condition().unwrap();
    let class = ncl_conditions::condition_class_of(ctx, condition).unwrap();
    let expected = ConditionIdentifier::TypeError.class(ctx, runtime).unwrap();
    assert_eq!(class.as_word(), expected.as_word(), "{name}");
    let condition = Instance::from_word(condition);
    (
        slot_ref(ctx, condition, 0).unwrap(),
        slot_ref(ctx, condition, 1).unwrap(),
    )
}

fn assert_type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
    datum: Word,
    expected_type: &str,
) {
    let actual = type_error(runtime, ctx, name, args);
    let expected = (datum, symbol(runtime, ctx, expected_type));
    assert_eq!(actual, expected, "{name}");
}

#[test]
fn integer_operations_name_the_argument_that_is_not_an_integer() {
    let (runtime, mut ctx) = setup();
    let bad = Word::TRUE;
    let one = Word::fixnum(1);
    for name in [
        "GCD",
        "LCM",
        "ISQRT",
        "LOGNOT",
        "LOGCOUNT",
        "INTEGER-LENGTH",
        "LOGAND",
        "LOGIOR",
        "LOGXOR",
        "LOGEQV",
    ] {
        assert_type_error(&runtime, &mut ctx, name, &[bad], bad, "INTEGER");
    }
    for name in [
        "GCD", "LCM", "ASH", "LOGAND", "LOGIOR", "LOGXOR", "LOGEQV", "LOGNAND", "LOGNOR",
        "LOGANDC1", "LOGANDC2", "LOGORC1", "LOGORC2", "LOGTEST", "LOGBITP",
    ] {
        for args in [[bad, one], [one, bad]] {
            assert_type_error(&runtime, &mut ctx, name, &args, bad, "INTEGER");
        }
    }
}

#[test]
fn negative_integers_outside_the_domain_are_not_unsigned_bytes() {
    let (runtime, mut ctx) = setup();
    let negative = Word::fixnum(-1);
    let one = Word::fixnum(1);
    for (name, args) in [("ISQRT", vec![negative]), ("LOGBITP", vec![negative, one])] {
        assert_type_error(&runtime, &mut ctx, name, &args, negative, "UNSIGNED-BYTE");
    }
}

#[test]
fn real_and_number_operations_name_the_offending_argument() {
    let (runtime, mut ctx) = setup();
    let bad = Word::TRUE;
    let one = Word::fixnum(1);
    for name in ["RATIONAL", "RATIONALIZE", "FLOAT", "FLOOR", "FROUND"] {
        assert_type_error(&runtime, &mut ctx, name, &[bad], bad, "REAL");
    }
    for name in ["MOD", "REM", "TRUNCATE"] {
        for args in [[bad, one], [one, bad]] {
            assert_type_error(&runtime, &mut ctx, name, &args, bad, "REAL");
        }
    }
    for name in ["REALPART", "IMAGPART", "PHASE"] {
        assert_type_error(&runtime, &mut ctx, name, &[bad], bad, "NUMBER");
    }
}

#[test]
fn random_names_its_limit_type_and_random_state() {
    let (runtime, mut ctx) = setup();
    let half: Word = make_ratio(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
        .unwrap()
        .into();
    let negative: Word = make_double(&mut ctx, &runtime, -1.0).unwrap().into();
    let infinite: Word = make_double(&mut ctx, &runtime, f64::INFINITY)
        .unwrap()
        .into();
    let [or, integer, float] =
        ["OR", "INTEGER", "FLOAT"].map(|name| symbol(&runtime, &mut ctx, name));
    for limit in [Word::fixnum(0), Word::TRUE, half, negative, infinite] {
        let (datum, expected) = type_error(&runtime, &mut ctx, "RANDOM", &[limit]);
        assert_eq!(datum, limit);
        assert_eq!(car(&ctx, expected).unwrap(), or);
        let alternatives = cdr(&ctx, expected).unwrap();
        let integers = car(&ctx, alternatives).unwrap();
        assert_eq!(car(&ctx, integers).unwrap(), integer);
        let minimum = cdr(&ctx, integers).unwrap();
        assert_eq!(car(&ctx, minimum).unwrap(), Word::fixnum(1));
        let last = cdr(&ctx, alternatives).unwrap();
        assert_eq!(cdr(&ctx, last).unwrap(), Word::NIL);
        let floats = car(&ctx, last).unwrap();
        assert_eq!(car(&ctx, floats).unwrap(), float);
        let bounds = cdr(&ctx, floats).unwrap();
        let exclusive = car(&ctx, bounds).unwrap();
        assert_eq!(car(&ctx, exclusive).unwrap(), Word::fixnum(0));
    }

    let bad = Word::fixnum(7);
    let args = [Word::fixnum(10), bad];
    assert_type_error(&runtime, &mut ctx, "RANDOM", &args, bad, "RANDOM-STATE");
    assert_type_error(
        &runtime,
        &mut ctx,
        "MAKE-RANDOM-STATE",
        &[bad],
        bad,
        "RANDOM-STATE",
    );
}

#[test]
fn random_limit_errors_survive_collection_and_report_an_exhausted_heap() {
    let (runtime, mut ctx) = setup();
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let (datum, expected) = type_error(&runtime, &mut ctx, "RANDOM", &[Word::fixnum(0)]);
    assert_eq!(datum, Word::fixnum(0));
    assert!(expected.is_cons());
    ctx.set_gc_stress(false);

    for successful in 0..7 {
        ctx.thread_access()
            .set_fail_allocation_after_for_test(successful)
            .unwrap();
        let result = call(&runtime, &mut ctx, "RANDOM", &[Word::fixnum(0)]);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .unwrap();
        ctx.take_pending_condition();
        assert!(
            matches!(result, Err(ObjectError::Storage(_))),
            "{successful}: {result:?}"
        );
    }
}
