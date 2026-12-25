#![expect(clippy::unwrap_used, reason = "tests assert on type predicates")]

//! Type predicates for each implemented type.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, ObjectError, Package, Runtime, ThreadContext, Word, allocate, make_cons,
    make_double, make_instance, make_simple_vector, make_specialized_array, make_string, put,
};
use ncl_types::{ArrayDimension, IntegerBound, NamedType, TypeError, TypeSpecifier, Value, typep};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

const fn named(name: NamedType) -> TypeSpecifier {
    TypeSpecifier::Named(name)
}

const fn general(element_type: ArrayElementType, initial_element: Word) -> ArrayOptions {
    ArrayOptions {
        element_type,
        initial_element,
        adjustable: false,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    }
}

#[test]
fn top_bottom_and_boolean() {
    let (runtime, mut ctx) = setup();
    assert!(typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::T)).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::Nil)).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::Boolean)).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::TRUE, &named(NamedType::Boolean)).unwrap());
    assert!(
        !typep(
            &mut ctx,
            &runtime,
            Word::fixnum(1),
            &named(NamedType::Boolean)
        )
        .unwrap()
    );
}

#[test]
fn fixnum_and_numeric_tower() {
    let (runtime, mut ctx) = setup();
    let five = Word::fixnum(5);
    assert!(typep(&mut ctx, &runtime, five, &named(NamedType::Fixnum)).unwrap());
    assert!(typep(&mut ctx, &runtime, five, &named(NamedType::Integer)).unwrap());
    assert!(typep(&mut ctx, &runtime, five, &named(NamedType::Rational)).unwrap());
    assert!(typep(&mut ctx, &runtime, five, &named(NamedType::Real)).unwrap());
    assert!(typep(&mut ctx, &runtime, five, &named(NamedType::Number)).unwrap());
    assert!(!typep(&mut ctx, &runtime, five, &named(NamedType::Float)).unwrap());
    assert!(!typep(&mut ctx, &runtime, five, &named(NamedType::Complex)).unwrap());
    assert!(!typep(&mut ctx, &runtime, five, &named(NamedType::String)).unwrap());

    let big = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap()
        .into();
    assert!(typep(&mut ctx, &runtime, big, &named(NamedType::Integer)).unwrap());
    assert!(!typep(&mut ctx, &runtime, big, &named(NamedType::Fixnum)).unwrap());
}

#[test]
fn double_float_and_complex() {
    let (runtime, mut ctx) = setup();
    let double = make_double(&mut ctx, &runtime, 1.5).unwrap().into();
    assert!(typep(&mut ctx, &runtime, double, &named(NamedType::DoubleFloat)).unwrap());
    assert!(typep(&mut ctx, &runtime, double, &named(NamedType::Float)).unwrap());
    assert!(typep(&mut ctx, &runtime, double, &named(NamedType::Real)).unwrap());
    assert!(!typep(&mut ctx, &runtime, double, &named(NamedType::Integer)).unwrap());

    let complex = ncl_object::make_complex(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
        .unwrap()
        .into();
    assert!(typep(&mut ctx, &runtime, complex, &named(NamedType::Complex)).unwrap());
    assert!(typep(&mut ctx, &runtime, complex, &named(NamedType::Number)).unwrap());
    assert!(!typep(&mut ctx, &runtime, complex, &named(NamedType::Real)).unwrap());
}

#[test]
fn cons_list_and_null() {
    let (runtime, mut ctx) = setup();
    let cons = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL).unwrap();
    assert!(typep(&mut ctx, &runtime, cons, &named(NamedType::Cons)).unwrap());
    assert!(typep(&mut ctx, &runtime, cons, &named(NamedType::List)).unwrap());
    assert!(typep(&mut ctx, &runtime, cons, &named(NamedType::Sequence)).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::List)).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::Null)).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::Symbol)).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::NIL, &named(NamedType::Cons)).unwrap());
}

#[test]
fn symbol_and_keyword() {
    let (runtime, mut ctx) = setup();
    let symbol = {
        let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        Package::from_word(package)
            .intern(&mut ctx, &runtime, "FOO")
            .unwrap()
            .0
    };
    assert!(typep(&mut ctx, &runtime, symbol, &named(NamedType::Symbol)).unwrap());
    assert!(!typep(&mut ctx, &runtime, symbol, &named(NamedType::Keyword)).unwrap());

    let keyword = {
        let package = runtime.find_package(&ctx, "KEYWORD").unwrap();
        Package::from_word(package)
            .intern(&mut ctx, &runtime, "FOO")
            .unwrap()
            .0
    };
    assert!(typep(&mut ctx, &runtime, keyword, &named(NamedType::Symbol)).unwrap());
    assert!(typep(&mut ctx, &runtime, keyword, &named(NamedType::Keyword)).unwrap());
}

#[test]
fn string_vector_array_and_bit_vector() {
    let (runtime, mut ctx) = setup();
    let string = make_string(&mut ctx, &runtime, &['a', 'b']).unwrap();
    assert!(typep(&mut ctx, &runtime, string, &named(NamedType::String)).unwrap());
    assert!(typep(&mut ctx, &runtime, string, &named(NamedType::Vector)).unwrap());
    assert!(typep(&mut ctx, &runtime, string, &named(NamedType::Array)).unwrap());
    assert!(typep(&mut ctx, &runtime, string, &named(NamedType::Sequence)).unwrap());

    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)]).unwrap();
    assert!(typep(&mut ctx, &runtime, vector, &named(NamedType::SimpleVector)).unwrap());
    assert!(typep(&mut ctx, &runtime, vector, &named(NamedType::Vector)).unwrap());
    assert!(typep(&mut ctx, &runtime, vector, &named(NamedType::Array)).unwrap());

    let bits = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(0), Word::fixnum(1)],
    )
    .unwrap();
    assert!(typep(&mut ctx, &runtime, bits, &named(NamedType::BitVector)).unwrap());
    assert!(typep(&mut ctx, &runtime, bits, &named(NamedType::Vector)).unwrap());

    let options = general(ArrayElementType::T, Word::NIL);
    let array = make_array(&mut ctx, &runtime, &[2, 3], options).unwrap();
    assert!(typep(&mut ctx, &runtime, array, &named(NamedType::Array)).unwrap());
    assert!(!typep(&mut ctx, &runtime, array, &named(NamedType::Vector)).unwrap());
}

#[test]
fn a_heap_array_is_simple_unless_it_was_made_otherwise() {
    let (runtime, mut ctx) = setup();
    let plain = general(ArrayElementType::T, Word::NIL);
    let target = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; 6]).unwrap();
    let cases: [(&str, &[usize], ArrayOptions, bool); 7] = [
        ("rank 0", &[], plain, true),
        ("rank 2", &[2, 3], plain, true),
        (
            "fixnum vector",
            &[2],
            general(ArrayElementType::Fixnum, Word::fixnum(0)),
            true,
        ),
        (
            "adjustable",
            &[2, 3],
            ArrayOptions {
                adjustable: true,
                ..plain
            },
            false,
        ),
        (
            "fill pointer",
            &[2],
            ArrayOptions {
                fill_pointer: Some(1),
                ..plain
            },
            false,
        ),
        (
            "displaced",
            &[2, 3],
            ArrayOptions {
                displaced_to: Some(target),
                ..plain
            },
            false,
        ),
        (
            "displaced vector",
            &[2],
            ArrayOptions {
                displaced_to: Some(target),
                displaced_index_offset: 1,
                ..plain
            },
            false,
        ),
    ];
    for (name, dimensions, options, simple) in cases {
        let array = make_array(&mut ctx, &runtime, dimensions, options).unwrap();
        assert_eq!(
            typep(&mut ctx, &runtime, array, &named(NamedType::SimpleArray)).unwrap(),
            simple,
            "{name}"
        );
        assert!(
            typep(&mut ctx, &runtime, array, &named(NamedType::Array)).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn a_heap_array_without_its_flags_is_malformed() {
    let (runtime, mut ctx) = setup();
    let array = allocate(
        &mut ctx,
        &runtime,
        ncl_object::layout::widetag::NON_SIMPLE_ARRAY,
        2,
    )
    .unwrap();
    for slot in [
        ncl_object::layout::array_offset::ELEMENT_TYPE,
        ncl_object::layout::array_offset::RANK,
    ] {
        put(&mut ctx, array, slot, Word::fixnum(0)).unwrap();
    }
    assert!(typep(&mut ctx, &runtime, array, &named(NamedType::SimpleArray)).is_err());
}

#[test]
fn random_states_and_restarts_are_instances_of_the_registered_class() {
    for (name, specifier) in [
        ("RANDOM-STATE", NamedType::RandomState),
        ("RESTART", NamedType::Restart),
    ] {
        let (runtime, mut ctx) = setup();
        let class = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; 3]).unwrap();
        let other_class = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; 3]).unwrap();
        let state = make_instance(&mut ctx, &runtime, class, &[])
            .unwrap()
            .into();
        let other = make_instance(&mut ctx, &runtime, other_class, &[])
            .unwrap()
            .into();
        let specifier = named(specifier);
        assert!(!typep(&mut ctx, &runtime, state, &specifier).unwrap());
        runtime.define_class(&mut ctx, name, class).unwrap();
        assert!(typep(&mut ctx, &runtime, state, &specifier).unwrap());
        assert!(!typep(&mut ctx, &runtime, other, &specifier).unwrap());
        assert!(!typep(&mut ctx, &runtime, Word::fixnum(1), &specifier).unwrap());
        assert!(!typep(&mut ctx, &runtime, class, &specifier).unwrap());
    }
}

#[test]
fn hash_table() {
    let (runtime, mut ctx) = setup();
    let table = allocate(
        &mut ctx,
        &runtime,
        ncl_object::layout::widetag::HASH_TABLE,
        1,
    )
    .unwrap();
    assert!(typep(&mut ctx, &runtime, table, &named(NamedType::HashTable)).unwrap());
}

#[test]
fn integer_range() {
    let (runtime, mut ctx) = setup();
    let spec = TypeSpecifier::IntegerRange {
        low: IntegerBound::Inclusive(0),
        high: IntegerBound::Inclusive(10),
    };
    assert!(typep(&mut ctx, &runtime, Word::fixnum(5), &spec).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::fixnum(0), &spec).unwrap());
    assert!(typep(&mut ctx, &runtime, Word::fixnum(10), &spec).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::fixnum(11), &spec).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::fixnum(-1), &spec).unwrap());
}

#[test]
fn compound_and_or_not_member_eql() {
    let (runtime, mut ctx) = setup();
    let one = Word::fixnum(1);
    let integer = named(NamedType::Integer);
    let string = named(NamedType::String);

    let or = TypeSpecifier::Or(vec![integer, string]);
    assert!(typep(&mut ctx, &runtime, one, &or).unwrap());

    let and = TypeSpecifier::And(vec![named(NamedType::Number), named(NamedType::Integer)]);
    assert!(typep(&mut ctx, &runtime, one, &and).unwrap());

    let not = TypeSpecifier::Not(Box::new(named(NamedType::Cons)));
    assert!(typep(&mut ctx, &runtime, one, &not).unwrap());

    let member = TypeSpecifier::Member(vec![Value::Integer(1), Value::Integer(2)]);
    assert!(typep(&mut ctx, &runtime, one, &member).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::fixnum(3), &member).unwrap());

    let eql = TypeSpecifier::Eql(Value::Integer(1));
    assert!(typep(&mut ctx, &runtime, one, &eql).unwrap());
    assert!(!typep(&mut ctx, &runtime, Word::fixnum(2), &eql).unwrap());
}

#[test]
fn array_and_vector_dimension_checks() {
    let (runtime, mut ctx) = setup();
    let vector =
        make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)]).unwrap();
    let sized = TypeSpecifier::Vector {
        element_type: None,
        size: Some(ArrayDimension::Exact(2)),
    };
    assert!(typep(&mut ctx, &runtime, vector, &sized).unwrap());

    let wrong = TypeSpecifier::Vector {
        element_type: None,
        size: Some(ArrayDimension::Exact(3)),
    };
    assert!(!typep(&mut ctx, &runtime, vector, &wrong).unwrap());

    let options = general(ArrayElementType::T, Word::NIL);
    let array = make_array(&mut ctx, &runtime, &[2, 3], options).unwrap();
    let dims = TypeSpecifier::Array {
        element_type: None,
        dimensions: Some(ncl_types::ArrayDimensions::Ranks(vec![
            ArrayDimension::Exact(2),
            ArrayDimension::Exact(3),
        ])),
        simple: false,
    };
    assert!(typep(&mut ctx, &runtime, array, &dims).unwrap());
}

#[test]
fn satisfies_and_deftype_error() {
    let (runtime, mut ctx) = setup();
    let _predicate = {
        let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        Package::from_word(package)
            .intern(&mut ctx, &runtime, "PRED")
            .unwrap()
            .0
    };
    let satisfies = TypeSpecifier::Satisfies(Value::Symbol("PREDICATE".to_owned()));
    assert!(matches!(
        typep(&mut ctx, &runtime, Word::NIL, &satisfies),
        Err(ncl_types::TypeError::CannotInvoke(Value::Symbol(word))) if word == "PREDICATE"
    ));

    let deftype = TypeSpecifier::Deftype {
        name: "PREDICATE".to_owned(),
        args: vec![],
    };
    assert!(matches!(
        typep(&mut ctx, &runtime, Word::NIL, &deftype),
        Err(ncl_types::TypeError::UnexpandedDeftype(word)) if word == "PREDICATE"
    ));
}

#[test]
fn character_typep_recognizes_the_character_family() {
    let (runtime, mut ctx) = setup();
    let graphic = Word::character(u32::from(b'a'));
    let control = Word::character(1);
    assert!(typep(&mut ctx, &runtime, graphic, &named(NamedType::Character)).unwrap());
    assert!(typep(&mut ctx, &runtime, graphic, &named(NamedType::BaseChar)).unwrap());
    assert!(typep(&mut ctx, &runtime, graphic, &named(NamedType::StandardChar)).unwrap());
    assert!(!typep(&mut ctx, &runtime, graphic, &named(NamedType::ExtendedChar)).unwrap());
    // A control character is still a character/base-char, but not standard.
    assert!(typep(&mut ctx, &runtime, control, &named(NamedType::Character)).unwrap());
    assert!(!typep(&mut ctx, &runtime, control, &named(NamedType::StandardChar)).unwrap());
    assert!(
        !typep(
            &mut ctx,
            &runtime,
            Word::fixnum(1),
            &named(NamedType::Character)
        )
        .unwrap()
    );
}

#[test]
fn an_unregistered_context_cannot_root_the_object() {
    let (runtime, mut registered) = setup();
    let cons = make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).unwrap();
    let mut ctx = ThreadContext::new();
    for (object, spec) in [
        (Word::NIL, TypeSpecifier::Or(vec![named(NamedType::T)])),
        (Word::NIL, TypeSpecifier::And(vec![named(NamedType::T)])),
        (
            cons,
            TypeSpecifier::Cons {
                car: Box::new(named(NamedType::T)),
                cdr: Box::new(named(NamedType::T)),
            },
        ),
    ] {
        assert!(matches!(
            typep(&mut ctx, &runtime, object, &spec),
            Err(TypeError::Object(ObjectError::Layout))
        ));
    }
}
