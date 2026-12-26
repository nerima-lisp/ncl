#![expect(clippy::unwrap_used, reason = "tests assert on type query results")]

use ncl_object::{Runtime, ThreadContext, Word, make_cons, make_simple_vector};

use super::subtypep_with_class_graph;
use crate::{NamedType, TypeSpecifier};

/// Register a class descriptor: name, direct superclasses, one more slot.
fn define(ctx: &mut ThreadContext, runtime: &Runtime, name: &str, supers: Word) -> Word {
    let symbol = runtime.find_package(ctx, "COMMON-LISP").unwrap();
    let symbol = ncl_object::Package::from_word(symbol)
        .intern(ctx, runtime, name)
        .unwrap()
        .0;
    let class = make_simple_vector(ctx, runtime, &[symbol, supers, Word::NIL]).unwrap();
    runtime.define_class(ctx, name, class).unwrap();
    class
}

fn class(name: &str) -> TypeSpecifier {
    TypeSpecifier::Class(name.to_owned())
}

#[test]
fn class_operands_follow_the_class_graph_through_compound_forms() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let base = define(&mut ctx, &runtime, "BASE", Word::NIL);
    let supers = make_cons(&mut ctx, &runtime, base, Word::NIL).unwrap();
    define(&mut ctx, &runtime, "DERIVED", supers);

    let derived = || class("DERIVED");
    let base = || class("BASE");
    let integer = || TypeSpecifier::Named(NamedType::Integer);
    let or = TypeSpecifier::Or;
    let and = TypeSpecifier::And;
    let cases = [
        (derived(), base(), (true, true)),
        (base(), derived(), (false, true)),
        (or(vec![derived(), base()]), base(), (true, true)),
        (or(vec![base(), derived()]), derived(), (false, true)),
        (or(vec![class("MISSING")]), base(), (false, false)),
        (
            TypeSpecifier::Named(NamedType::List),
            or(vec![
                TypeSpecifier::Named(NamedType::Cons),
                TypeSpecifier::Named(NamedType::Null),
                and(vec![base(), TypeSpecifier::Named(NamedType::Symbol)]),
            ]),
            (true, true),
        ),
        (
            integer(),
            or(vec![
                TypeSpecifier::Named(NamedType::Fixnum),
                TypeSpecifier::Named(NamedType::Bignum),
                and(vec![base(), TypeSpecifier::Named(NamedType::Symbol)]),
            ]),
            (true, true),
        ),
        (derived(), or(vec![integer(), base()]), (true, true)),
        (base(), or(vec![derived()]), (false, true)),
        (base(), or(vec![derived(), integer()]), (false, false)),
        (and(vec![derived(), integer()]), base(), (true, true)),
        (and(vec![base()]), derived(), (false, false)),
        (derived(), and(vec![base(), derived()]), (true, true)),
        (base(), and(vec![derived()]), (false, true)),
        (base(), and(vec![integer()]), (false, false)),
    ];
    for (sub, sup, expected) in cases {
        let actual = subtypep_with_class_graph(&mut ctx, &runtime, &sub, &sup).unwrap();
        assert_eq!(actual, expected, "{sub:?} {sup:?}");
    }
}

#[test]
fn every_named_type_can_be_compared_with_a_class() {
    use NamedType::{
        Array, BaseChar, BaseString, Bignum, BitVector, Character, CompiledFunction, Complex,
        DoubleFloat, ExtendedChar, Float, Function, HashTable, LongFloat, Package, RandomState,
        Ratio, Rational, Real, Restart, Sequence, ShortFloat, SimpleArray, SimpleBaseString,
        SimpleBitVector, SimpleString, SimpleVector, SingleFloat, StandardChar, Structure, Vector,
    };
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    define(&mut ctx, &runtime, "BASE", Word::NIL);
    for named in [
        Array,
        BaseChar,
        BaseString,
        Bignum,
        BitVector,
        Character,
        CompiledFunction,
        Complex,
        DoubleFloat,
        ExtendedChar,
        Float,
        Function,
        HashTable,
        LongFloat,
        Package,
        RandomState,
        Ratio,
        Rational,
        Real,
        Restart,
        Sequence,
        ShortFloat,
        SimpleArray,
        SimpleBaseString,
        SimpleBitVector,
        SimpleString,
        SimpleVector,
        SingleFloat,
        StandardChar,
        Structure,
        Vector,
    ] {
        let sup = TypeSpecifier::Named(named);
        let answer = subtypep_with_class_graph(&mut ctx, &runtime, &class("BASE"), &sup).unwrap();
        assert!(!answer.0, "{named:?}");
    }
}

#[test]
fn unusable_class_descriptors_never_answer_that_a_class_is_a_subtype() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    define(&mut ctx, &runtime, "BASE", Word::NIL);
    runtime
        .define_class(&mut ctx, "NOT-A-VECTOR", Word::fixnum(5))
        .unwrap();
    let unnamed =
        make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1), Word::NIL, Word::NIL]).unwrap();
    runtime.define_class(&mut ctx, "UNNAMED", unnamed).unwrap();
    for name in ["NOT-A-VECTOR", "UNNAMED"] {
        let answer =
            subtypep_with_class_graph(&mut ctx, &runtime, &class(name), &class("BASE")).unwrap();
        assert!(!answer.0, "{name}");
    }

    let other = define(&mut ctx, &runtime, "OTHER", Word::NIL);
    let improper = make_cons(&mut ctx, &runtime, other, Word::fixnum(5)).unwrap();
    define(&mut ctx, &runtime, "IMPROPER", improper);
    define(&mut ctx, &runtime, "SCALAR", Word::fixnum(5));
    for name in ["IMPROPER", "SCALAR"] {
        let answer = subtypep_with_class_graph(&mut ctx, &runtime, &class(name), &class("BASE"));
        assert!(answer.is_err(), "{name}");
    }
}

/// Whether a named type and an unrelated class are disjoint depends on that
/// class's superclasses too, so a broken graph there is reported.
#[test]
fn a_broken_second_class_graph_is_reported_when_looking_for_structure_classes() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    define(&mut ctx, &runtime, "STRUCTURE-OBJECT", Word::NIL);
    define(&mut ctx, &runtime, "SYMBOL", Word::NIL);
    define(&mut ctx, &runtime, "SCALAR", Word::fixnum(5));
    let sub = TypeSpecifier::Named(NamedType::Symbol);
    let answer = subtypep_with_class_graph(&mut ctx, &runtime, &sub, &class("SCALAR"));
    assert!(answer.is_err());
}

#[test]
fn a_broken_class_graph_is_reported_through_compound_forms() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    define(&mut ctx, &runtime, "BASE", Word::NIL);
    define(&mut ctx, &runtime, "SCALAR", Word::fixnum(5));
    let broken = || vec![class("SCALAR")];
    let cases = [
        (TypeSpecifier::Or(broken()), class("BASE")),
        (class("SCALAR"), TypeSpecifier::Or(vec![class("BASE")])),
        (TypeSpecifier::And(broken()), class("BASE")),
        (class("SCALAR"), TypeSpecifier::And(vec![class("BASE")])),
    ];
    for (sub, sup) in cases {
        let answer = subtypep_with_class_graph(&mut ctx, &runtime, &sub, &sup);
        assert!(answer.is_err(), "{sub:?} {sup:?}");
    }

    define(&mut ctx, &runtime, "CONS", Word::fixnum(5));
    let atom = TypeSpecifier::Named(NamedType::Atom);
    let answer = subtypep_with_class_graph(&mut ctx, &runtime, &class("BASE"), &atom);
    assert!(answer.is_err());
}
