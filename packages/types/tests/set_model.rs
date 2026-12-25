#![expect(clippy::unwrap_used, reason = "tests assert on type query results")]

//! `subtypep` and `typep` on specifiers read from their written form.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word,
    make_bignum_from_i128, make_cons, make_double, make_ratio, make_simple_vector,
    make_specialized_array, make_string,
};
use ncl_types::{
    NumberKind, RealBound, TypeError, TypeSpecifier, Value, parse_type_specifier,
    parse_type_specifier_with_runtime, serialize_value, subtypep, typep,
};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Lisp {
    fn new() -> Self {
        let runtime = Runtime::new().unwrap();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        Self { runtime, ctx }
    }

    fn fail_allocation_after(&mut self, count: usize) {
        self.ctx
            .thread_access()
            .set_fail_allocation_after_for_test(count)
            .unwrap();
    }

    fn symbol(&mut self, package: &str, name: &str) -> Word {
        let package = self.runtime.find_package(&self.ctx, package).unwrap();
        Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)
            .unwrap()
            .0
    }

    fn atom(&mut self, text: &str) -> Word {
        if text == "NIL" {
            Word::NIL
        } else if text == "T" {
            Word::TRUE
        } else if let Ok(integer) = text.parse::<i64>() {
            Word::fixnum(integer)
        } else if let Some((Ok(numerator), Ok(denominator))) = text
            .split_once('/')
            .map(|(above, below)| (above.parse(), below.parse()))
        {
            make_ratio(
                &mut self.ctx,
                &self.runtime,
                Word::fixnum(numerator),
                Word::fixnum(denominator),
            )
            .unwrap()
            .into()
        } else if let Ok(float) = text.parse::<f64>() {
            make_double(&mut self.ctx, &self.runtime, float)
                .unwrap()
                .into()
        } else if let Some(name) = text.strip_prefix(':') {
            self.symbol("KEYWORD", name)
        } else if let Some(name) = text.strip_prefix("#\\") {
            Word::character(u32::from(name.chars().next().unwrap()))
        } else {
            self.symbol("COMMON-LISP", text)
        }
    }

    fn read(&mut self, tokens: &mut std::vec::IntoIter<String>) -> Word {
        let token = tokens.next().unwrap();
        if token != "(" {
            return self.atom(&token);
        }
        let mut items = Vec::new();
        while tokens.as_slice().first().unwrap() != ")" {
            items.push(self.read(tokens));
        }
        tokens.next();
        items.into_iter().rev().fold(Word::NIL, |tail, item| {
            make_cons(&mut self.ctx, &self.runtime, item, tail).unwrap()
        })
    }

    fn form(&mut self, text: &str) -> Word {
        let tokens: Vec<String> = text
            .replace('(', " ( ")
            .replace(')', " ) ")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        self.read(&mut tokens.into_iter())
    }

    fn spec(&mut self, text: &str) -> TypeSpecifier {
        let form = self.form(text);
        parse_type_specifier(&mut self.ctx, form).unwrap()
    }

    fn check(&mut self, object: Word, text: &str) -> bool {
        let spec = self.spec(text);
        typep(&mut self.ctx, &self.runtime, object, &spec).unwrap()
    }
}

const YES: (bool, bool) = (true, true);
const NO: (bool, bool) = (false, true);
const UNKNOWN: (bool, bool) = (false, false);

#[test]
fn subtypep_compares_types_as_sets() {
    let mut lisp = Lisp::new();
    let cases = [
        ("STRING", "VECTOR", YES),
        ("SIMPLE-STRING", "SIMPLE-ARRAY", YES),
        ("SIMPLE-BASE-STRING", "SIMPLE-ARRAY", YES),
        ("BASE-STRING", "STRING", YES),
        ("STRING", "(VECTOR CHARACTER)", YES),
        ("(VECTOR NIL)", "STRING", NO),
        ("(VECTOR CHARACTER)", "STRING", YES),
        ("(SIMPLE-STRING 3)", "(STRING 3)", YES),
        ("(STRING 3)", "(SIMPLE-STRING 3)", NO),
        ("(SIMPLE-ARRAY CHARACTER (*))", "SIMPLE-STRING", YES),
        ("BIT-VECTOR", "STRING", NO),
        ("(SIMPLE-BIT-VECTOR 2)", "(BIT-VECTOR *)", YES),
        ("(SIMPLE-VECTOR 2)", "(VECTOR T 2)", YES),
        ("(VECTOR BIT)", "BIT-VECTOR", YES),
        ("(ARRAY T (2 3))", "(ARRAY T 2)", YES),
        ("(ARRAY T 2)", "(ARRAY T (2 3))", NO),
        ("(ARRAY T (2 *))", "(ARRAY T (* 3))", NO),
        ("(ARRAY T 0)", "VECTOR", NO),
        ("(ARRAY FIXNUM)", "(ARRAY T)", NO),
        (
            "(ARRAY (UNSIGNED-BYTE 8))",
            "(ARRAY (UNSIGNED-BYTE 16))",
            YES,
        ),
        ("(ARRAY (SIGNED-BYTE 8))", "ARRAY", YES),
        ("(ARRAY FLOAT)", "(ARRAY DOUBLE-FLOAT)", YES),
        ("(ARRAY NIL)", "(ARRAY T)", YES),
        ("(ARRAY T)", "(ARRAY NIL)", YES),
        ("(VECTOR T)", "(VECTOR NIL)", YES),
        ("(ARRAY (OR))", "(ARRAY NIL)", YES),
        ("(ARRAY SOMETHING)", "ARRAY", YES),
        ("(ARRAY SOMETHING)", "STRING", UNKNOWN),
        ("ARRAY", "(ARRAY SOMETHING)", UNKNOWN),
        ("BASE-CHAR", "CHARACTER", YES),
        ("CHARACTER", "BASE-CHAR", YES),
        ("STANDARD-CHAR", "BASE-CHAR", YES),
        ("CHARACTER", "STANDARD-CHAR", NO),
        ("EXTENDED-CHAR", "NIL", YES),
        ("(EQL #\\a)", "STANDARD-CHAR", YES),
        ("CHARACTER", "STRING", NO),
        ("UNSIGNED-BYTE", "(INTEGER 0 *)", YES),
        ("(INTEGER 0 *)", "UNSIGNED-BYTE", YES),
        ("SIGNED-BYTE", "INTEGER", YES),
        ("BIT", "(MOD 2)", YES),
        ("(UNSIGNED-BYTE 8)", "(SIGNED-BYTE 9)", YES),
        ("(SIGNED-BYTE 8)", "(UNSIGNED-BYTE 8)", NO),
        ("(UNSIGNED-BYTE *)", "UNSIGNED-BYTE", YES),
        ("(UNSIGNED-BYTE 100)", "UNSIGNED-BYTE", YES),
        ("(UNSIGNED-BYTE 126)", "UNSIGNED-BYTE", YES),
        ("(UNSIGNED-BYTE 127)", "UNSIGNED-BYTE", UNKNOWN),
        ("(UNSIGNED-BYTE 64)", "INTEGER", YES),
        ("(UNSIGNED-BYTE 64)", "(UNSIGNED-BYTE 63)", NO),
        ("(UNSIGNED-BYTE 64)", "(SIGNED-BYTE 65)", YES),
        ("(UNSIGNED-BYTE 64)", "(SIGNED-BYTE 64)", NO),
        (
            "(ARRAY (UNSIGNED-BYTE 64))",
            "(ARRAY (UNSIGNED-BYTE 8))",
            YES,
        ),
        ("(ARRAY (UNSIGNED-BYTE 64))", "(ARRAY T)", NO),
        ("(SIGNED-BYTE 127)", "INTEGER", YES),
        ("(SIGNED-BYTE 128)", "INTEGER", UNKNOWN),
        ("(ARRAY * NIL)", "(ARRAY * 0)", YES),
        ("(ARRAY * 0)", "(ARRAY * NIL)", YES),
        ("(SIMPLE-ARRAY T NIL)", "(ARRAY T NIL)", YES),
        ("(ARRAY T NIL)", "(ARRAY T (*))", NO),
        ("(INTEGER (0) (2))", "(EQL 1)", YES),
        ("(INTEGER 0 2)", "(MEMBER 0 1 2)", YES),
        (
            "(AND (INTEGER 0 9) (NOT (INTEGER 3 9)))",
            "(INTEGER 0 2)",
            YES,
        ),
        ("FIXNUM", "BIGNUM", NO),
        ("BIGNUM", "INTEGER", YES),
        ("RATIONAL", "(OR INTEGER RATIO)", YES),
        ("(RATIONAL 1 1)", "INTEGER", YES),
        ("(RATIONAL 1 2)", "INTEGER", NO),
        ("(REAL 0 1)", "(OR (RATIONAL 0 1) (FLOAT 0.0 1.0))", YES),
        ("(FLOAT 0.0)", "(OR (FLOAT (0.0)) (MEMBER 0.0))", NO),
        ("(FLOAT 0.0)", "(OR (FLOAT (0.0)) (MEMBER -0.0))", NO),
        ("(FLOAT 0.0)", "(OR (FLOAT (0.0)) (MEMBER 0.0 -0.0))", YES),
        ("(MEMBER -0.0)", "(FLOAT 0.0 1.0)", YES),
        ("(MEMBER -0.0)", "(MEMBER 0.0)", NO),
        ("INTEGER", "(REAL 1e300)", NO),
        ("(INTEGER 0 10)", "(REAL 1e39)", NO),
        ("INTEGER", "(REAL * -1e300)", NO),
        ("(INTEGER 0 10)", "(REAL * 1e39)", YES),
        ("(REAL 1.0 1.0)", "(OR INTEGER FLOAT)", YES),
        ("(RATIONAL 1.0 1.0)", "INTEGER", YES),
        ("(AND (RATIONAL 0 1) (RATIONAL 1.0 2))", "INTEGER", YES),
        ("(ARRAY STANDARD-CHAR)", "(ARRAY T)", YES),
        ("(ARRAY (INTEGER 0 1))", "(ARRAY (UNSIGNED-BYTE 8))", YES),
        ("(ARRAY BIT)", "(ARRAY (INTEGER 0 1))", NO),
        ("(ARRAY (MOD 2))", "(ARRAY BIT)", YES),
        ("BIT-VECTOR", "(VECTOR BIT)", YES),
        ("(REAL 1e39)", "(OR RATIO FLOAT)", NO),
        ("(AND INTEGER (REAL 1e39))", "NIL", NO),
        ("(REAL * -1e39)", "(OR RATIO FLOAT)", NO),
        ("(FLOAT (1.0) 2.0)", "(FLOAT 1.0 *)", YES),
        ("(FLOAT 1.0 2.0)", "(FLOAT (1.0) *)", NO),
        ("(DOUBLE-FLOAT 0.5 1.5)", "(REAL 0 2)", YES),
        ("(REAL 0.5 1.5)", "(REAL 1 2)", NO),
        ("(INTEGER 1 3)", "(REAL 0.5 3.5)", YES),
        ("(REAL * *)", "REAL", YES),
        ("(INTEGER 2 3)", "(REAL 3/2 7/2)", YES),
        ("(INTEGER 1 3)", "(REAL 3/2 7/2)", NO),
        ("(INTEGER 2 4)", "(REAL 3/2 7/2)", NO),
        ("(AND INTEGER (REAL 3/2 7/2))", "(INTEGER 2 3)", YES),
        ("(AND INTEGER (REAL -7/2 -3/2))", "(INTEGER -3 -2)", YES),
        ("(AND INTEGER (REAL (-7/2) (-3/2)))", "(INTEGER -3 -2)", YES),
        ("(INTEGER -3 -2)", "(REAL -7/2 -3/2)", YES),
        ("(RATIONAL 0 (1/2))", "(RATIONAL 0 1/2)", YES),
        ("(RATIONAL 0 1/2)", "(RATIONAL 0 (1/2))", NO),
        ("(RATIONAL 1/3 3/8)", "(RATIONAL 1/11 8/21)", YES),
        ("(RATIONAL 1/3 8/21)", "(RATIONAL 1/11 3/8)", NO),
        ("(REAL 1/3 1/2)", "(REAL 0.25 0.5)", YES),
        ("(REAL 1/3 1/2)", "(REAL 0.25 (0.5))", NO),
        ("(REAL -1/2 -1/3)", "(REAL -0.5 -0.25)", YES),
        ("(REAL 0.1 1)", "(REAL 1/10 1)", YES),
        ("(REAL 1/10 1)", "(REAL 0.1 1)", NO),
        ("(REAL 1/3 1/2)", "(REAL 5e-324 1)", YES),
        ("(REAL 1/3 1/2)", "(REAL -1e300 1e300)", YES),
        ("(REAL 1e300)", "(REAL 1/3)", YES),
        ("(REAL 1/3 1/2)", "(REAL 1e300)", NO),
        ("(REAL 1/3 1/2)", "(REAL -1e999 1e999)", YES),
        ("(REAL 1/3 1/2)", "(REAL 1e999)", NO),
        ("(FLOAT 1/3 1/2)", "(FLOAT 0.0 0.5)", YES),
        ("(REAL 1/3 1/3)", "(EQL 1/3)", YES),
        ("(REAL 1/2 1/2)", "(EQL 1/2)", NO),
        ("(FLOAT 1/3 1)", "(FLOAT (1/3) 1)", YES),
        ("(FLOAT 1/2 1)", "(FLOAT (1/2) 1)", NO),
        ("(FLOAT 0 1/3)", "(FLOAT 0 (1/3))", YES),
        ("(FLOAT 1/10 1)", "(FLOAT 0.1 1)", YES),
        ("(FLOAT (1/10) 1)", "(FLOAT (0.1) 1)", NO),
        (
            "(FLOAT 331658525221951919/516834964551149911 1)",
            "(FLOAT (331658525221951919/516834964551149911) 1)",
            YES,
        ),
        (
            "(FLOAT 0 4340150607237703328/2549614780854668567)",
            "(FLOAT 0 (4340150607237703328/2549614780854668567))",
            YES,
        ),
        ("(FLOAT 9007199254740993 9007199254740993)", "NIL", YES),
        ("FLOAT", "(OR (FLOAT * 1/3) (FLOAT (1/3) *))", YES),
        ("(FLOAT 0 1)", "(OR (FLOAT 0 1/3) (FLOAT (1/3) 1))", YES),
        ("(AND FLOAT (NOT (FLOAT * 1/3)))", "(FLOAT (1/3) *)", YES),
        (
            "FLOAT",
            "(OR (FLOAT * 9007199254740993) (FLOAT (9007199254740993) *))",
            YES,
        ),
        ("FLOAT", "(OR (FLOAT * (1/3)) (FLOAT (1/3) *))", YES),
        ("FLOAT", "(OR (FLOAT * (1/2)) (FLOAT (1/2) *))", NO),
        ("FLOAT", "(OR (FLOAT * 1.5) (FLOAT (1.5) *))", YES),
        ("REAL", "(OR (REAL * 1/3) (REAL (1/3) *))", YES),
        ("REAL", "(OR (REAL * (1/3)) (REAL (1/3) *))", NO),
        ("(FLOAT * 1e999)", "(FLOAT -1e999 *)", YES),
        ("(FLOAT (1e999) *)", "NIL", YES),
        ("(FLOAT * (-1e999))", "NIL", YES),
        ("(EQL NAN)", "(MEMBER NAN CAR)", YES),
        ("(EQL 1/2)", "(RATIONAL 1/2 1/2)", YES),
        ("(RATIONAL 1/2 1/2)", "(MEMBER 1/2)", YES),
        ("(MEMBER 1/2 1/3)", "RATIO", YES),
        ("(EQL 1/2)", "INTEGER", NO),
        ("(EQL 4/2)", "(EQL 2)", YES),
        ("SHORT-FLOAT", "LONG-FLOAT", YES),
        ("SINGLE-FLOAT", "DOUBLE-FLOAT", YES),
        ("(EQL 1.5)", "(FLOAT 1.0 2.0)", YES),
        ("(EQL :A)", "KEYWORD", YES),
        ("(MEMBER CAR CDR)", "SYMBOL", YES),
        ("(MEMBER CAR CDR)", "(MEMBER CAR)", NO),
        ("(MEMBER CAR)", "(MEMBER CAR CDR)", YES),
        ("SYMBOL", "(NOT (MEMBER CAR))", NO),
        (
            "(AND (NOT (MEMBER CAR)) (NOT (MEMBER CDR)))",
            "(NOT (MEMBER CAR CDR))",
            YES,
        ),
        ("BOOLEAN", "SYMBOL", YES),
        ("BOOLEAN", "(MEMBER T NIL)", YES),
        ("CONS", "LIST", YES),
        ("(CONS INTEGER INTEGER)", "(CONS NUMBER T)", YES),
        ("(CONS NUMBER T)", "(CONS INTEGER *)", NO),
        ("(CONS INTEGER NIL)", "NIL", YES),
        ("(CONS NIL T)", "NIL", YES),
        ("(CONS (NOT CONS) T)", "(CONS ATOM T)", YES),
        ("(CONS T T)", "(CONS ATOM T)", NO),
        ("CONS", "(OR (CONS ATOM *) (CONS CONS *))", YES),
        ("(NOT CONS)", "ATOM", YES),
        ("LIST", "SEQUENCE", YES),
        ("SEQUENCE", "(OR LIST VECTOR)", YES),
        ("(NOT T)", "NIL", YES),
        ("(NOT NIL)", "T", YES),
        ("ATOM", "(NOT CONS)", YES),
        (
            "HASH-TABLE",
            "(NOT (OR STREAM PACKAGE RANDOM-STATE RESTART STRUCTURE-OBJECT))",
            YES,
        ),
        ("COMPILED-FUNCTION", "(FUNCTION)", YES),
        ("FUNCTION", "COMPILED-FUNCTION", YES),
        ("(FUNCTION (INTEGER) T)", "FUNCTION", YES),
        ("FUNCTION", "(FUNCTION (INTEGER) T)", UNKNOWN),
        ("NUMBER", "(OR REAL COMPLEX)", YES),
        ("(COMPLEX *)", "COMPLEX", YES),
        ("(COMPLEX RATIO)", "(COMPLEX FIXNUM)", YES),
        ("(COMPLEX (OR RATIO FIXNUM))", "(COMPLEX RATIONAL)", YES),
        ("(COMPLEX RATIONAL)", "(COMPLEX FLOAT)", NO),
        ("(COMPLEX REAL)", "COMPLEX", YES),
        ("COMPLEX", "(COMPLEX REAL)", YES),
        ("(COMPLEX NIL)", "NIL", YES),
        ("(COMPLEX SOMETHING)", "COMPLEX", YES),
        ("COMPLEX", "(COMPLEX SOMETHING)", UNKNOWN),
        ("SOMETHING", "T", YES),
        ("NIL", "SOMETHING", YES),
        ("(AND INTEGER (SATISFIES EVENP))", "NUMBER", YES),
        ("(AND INTEGER (SATISFIES EVENP))", "STRING", UNKNOWN),
        ("(OR STRING (SATISFIES EVENP))", "STRING", UNKNOWN),
    ];
    let mut mismatches = Vec::new();
    for (sub, sup, expected) in cases {
        let (a, b) = (lisp.spec(sub), lisp.spec(sup));
        let rejected = [&a, &b].iter().any(|spec| {
            matches!(
                spec,
                TypeSpecifier::Deftype { .. } | TypeSpecifier::Satisfies(_)
            )
        });
        let actual = subtypep(&a, &b).ok();
        if actual != (!rejected).then_some(expected) {
            mismatches.push((sub, sup, actual));
        }
    }
    assert_eq!(mismatches, Vec::new());
}

#[test]
fn typep_follows_the_same_specifiers() {
    let mut lisp = Lisp::new();
    let five = Word::fixnum(5);
    let half = make_ratio(
        &mut lisp.ctx,
        &lisp.runtime,
        Word::fixnum(1),
        Word::fixnum(2),
    )
    .unwrap()
    .into();
    let float = lisp.form("1.5");
    let above_fixnums = make_bignum_from_i128(&mut lisp.ctx, &lisp.runtime, 1 << 70).unwrap();
    let large_ratio = make_ratio(
        &mut lisp.ctx,
        &lisp.runtime,
        above_fixnums.into(),
        Word::fixnum(3),
    )
    .unwrap()
    .into();
    let big = ncl_object::make_bignum_from_i128(&mut lisp.ctx, &lisp.runtime, 1_i128 << 70)
        .unwrap()
        .into();
    let string = make_string(&mut lisp.ctx, &lisp.runtime, &['a', 'b', 'c']).unwrap();
    let vector = make_simple_vector(&mut lisp.ctx, &lisp.runtime, &[five]).unwrap();
    let bits = make_specialized_array(
        &mut lisp.ctx,
        &lisp.runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(1), Word::fixnum(0)],
    )
    .unwrap();
    let keyword = lisp.form(":A");
    let complex = ncl_object::make_complex(
        &mut lisp.ctx,
        &lisp.runtime,
        Word::fixnum(1),
        Word::fixnum(2),
    )
    .unwrap()
    .into();
    let cases = [
        (complex, "(COMPLEX (OR RATIO FIXNUM))", true),
        (complex, "(COMPLEX FIXNUM)", true),
        (complex, "(COMPLEX REAL)", true),
        (complex, "(COMPLEX FLOAT)", false),
        (complex, "(COMPLEX NIL)", false),
        (five, "(COMPLEX RATIONAL)", false),
        (five, "UNSIGNED-BYTE", true),
        (five, "(UNSIGNED-BYTE 2)", false),
        (five, "(SIGNED-BYTE 8)", true),
        (five, "(MOD 6)", true),
        (five, "BIT", false),
        (five, "(INTEGER)", true),
        (five, "(REAL 0 5)", true),
        (five, "(REAL 0 (5))", false),
        (five, "(REAL 4.5 *)", true),
        (five, "(FLOAT 0.0 *)", false),
        (five, "(RATIONAL -24 24)", true),
        (five, "(RATIONAL 6 24)", false),
        (five, "(RATIONAL * *)", true),
        (float, "(FLOAT (1.0) *)", true),
        (float, "(FLOAT (1.5) *)", false),
        (float, "(REAL 0 2)", true),
        (float, "(RATIONAL 0 2)", false),
        (float, "SINGLE-FLOAT", true),
        (float, "(EQL 1.5)", true),
        (half, "(REAL 0 1)", true),
        (half, "(RATIONAL (0) (1))", true),
        (half, "(REAL 1 *)", false),
        (half, "(REAL 1/2 1)", true),
        (half, "(REAL (1/2) 1)", false),
        (half, "(RATIONAL 1/3 (1/2))", false),
        (half, "(EQL 1/2)", true),
        (half, "(MEMBER 1/3 2)", false),
        (large_ratio, "(REAL 1/2 *)", true),
        (large_ratio, "(REAL * 1/2)", false),
        (large_ratio, "(EQL 1/2)", false),
        (five, "(REAL 9/2 11/2)", true),
        (five, "(INTEGER 0 4)", false),
        (five, "(REAL * 9/2)", false),
        (float, "(REAL 3/2 2)", true),
        (float, "(REAL (3/2) 2)", false),
        (half, "(REAL * 0.25)", false),
        (half, "(FLOAT 0.0 1.0)", false),
        (big, "(REAL 0 *)", true),
        (big, "(RATIONAL * 0)", false),
        (string, "(STRING)", true),
        (string, "(STRING 3)", true),
        (string, "(STRING 2)", false),
        (string, "(VECTOR CHARACTER)", true),
        (string, "(VECTOR T)", false),
        (string, "(VECTOR NIL)", false),
        (string, "(SIMPLE-STRING 3)", true),
        (string, "(BASE-STRING 3)", true),
        (string, "COMPILED-FUNCTION", false),
        (string, "(ARRAY SOMETHING)", true),
        (string, "SEQUENCE", true),
        (vector, "(VECTOR FIXNUM)", false),
        (vector, "(SIMPLE-VECTOR 1)", true),
        (vector, "STRING", false),
        (bits, "BIT-VECTOR", true),
        (bits, "(SIMPLE-BIT-VECTOR 2)", true),
        (bits, "(VECTOR BIT *)", true),
        (keyword, "(EQL :A)", true),
        (keyword, "(MEMBER B :A)", true),
        (keyword, "(MEMBER A)", false),
        (Word::TRUE, "SYMBOL", true),
    ];
    let mismatches: Vec<&str> = cases
        .into_iter()
        .filter(|&(object, text, expected)| lisp.check(object, text) != expected)
        .map(|(_, text, _)| text)
        .collect();
    assert_eq!(mismatches, Vec::<&str>::new());
}

#[test]
fn non_simple_arrays_are_typed_by_their_element_slot() {
    let mut lisp = Lisp::new();
    let array = make_array(
        &mut lisp.ctx,
        &lisp.runtime,
        &[4],
        ArrayOptions {
            element_type: ArrayElementType::Character,
            initial_element: Word::character(97),
            adjustable: false,
            fill_pointer: Some(4),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap();
    assert!(lisp.check(array, "(STRING 4)"));
    assert!(!lisp.check(array, "SIMPLE-STRING"));
    assert!(lisp.check(array, "(AND VECTOR (NOT SIMPLE-ARRAY))"));
}

#[test]
fn an_empty_dimension_list_is_rank_zero() {
    let mut lisp = Lisp::new();
    let options = ArrayOptions {
        element_type: ArrayElementType::T,
        initial_element: Word::fixnum(7),
        adjustable: false,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let scalar = make_array(&mut lisp.ctx, &lisp.runtime, &[], options).unwrap();
    let matrix = make_array(&mut lisp.ctx, &lisp.runtime, &[1, 1], options).unwrap();
    for text in ["(ARRAY * NIL)", "(ARRAY T NIL)", "(SIMPLE-ARRAY * NIL)"] {
        assert!(lisp.check(scalar, text), "{text}");
        assert!(!lisp.check(matrix, text), "{text}");
        let form = lisp.form(text);
        let spec = parse_type_specifier_with_runtime(&mut lisp.ctx, &lisp.runtime, form).unwrap();
        assert!(
            typep(&mut lisp.ctx, &lisp.runtime, scalar, &spec).unwrap(),
            "{text}"
        );
    }
}

#[test]
fn byte_types_wider_than_a_word_hold_their_own_range() {
    let mut lisp = Lisp::new();
    let limit = 1_i128 << 64;
    let cases = [
        (limit - 1, "(UNSIGNED-BYTE 64)", true),
        (limit, "(UNSIGNED-BYTE 64)", false),
        (-limit, "(UNSIGNED-BYTE 64)", false),
        (limit - 1, "(SIGNED-BYTE 65)", true),
        (limit, "(SIGNED-BYTE 65)", false),
        (-limit, "(SIGNED-BYTE 65)", true),
        (-limit - 1, "(SIGNED-BYTE 65)", false),
    ];
    for (value, text, expected) in cases {
        let object = ncl_object::make_bignum_from_i128(&mut lisp.ctx, &lisp.runtime, value)
            .unwrap()
            .into();
        assert_eq!(lisp.check(object, text), expected, "{value} {text}");
    }
    for negative in [false, true] {
        let limbs = [0, 0, 0, 0, 1];
        let object =
            ncl_object::make_bignum_from_limbs(&mut lisp.ctx, &lisp.runtime, negative, &limbs)
                .unwrap()
                .into();
        assert!(lisp.check(object, "INTEGER"));
        assert!(!lisp.check(object, "(SIGNED-BYTE 127)"));
        assert_eq!(lisp.check(object, "UNSIGNED-BYTE"), !negative);
    }
    for (element_type, expected) in [
        (ArrayElementType::Unsigned, true),
        (ArrayElementType::Signed, false),
    ] {
        let options = ArrayOptions {
            element_type,
            initial_element: Word::fixnum(0),
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        };
        let array = make_array(&mut lisp.ctx, &lisp.runtime, &[1], options).unwrap();
        assert_eq!(
            lisp.check(array, "(SIMPLE-ARRAY (UNSIGNED-BYTE 64) (1))"),
            expected,
            "{element_type:?}"
        );
    }
    assert!(lisp.check(Word::fixnum(0), "(UNSIGNED-BYTE 64)"));
    assert!(!lisp.check(Word::fixnum(-1), "(UNSIGNED-BYTE 64)"));
}

#[test]
fn malformed_range_and_width_forms_are_rejected() {
    let mut lisp = Lisp::new();
    for text in [
        "(REAL 0 1 2)",
        "(REAL FOO)",
        "(MOD 0)",
        "(MOD *)",
        "(SIGNED-BYTE -1)",
        "(STRING 1 2)",
        "(ARRAY * T)",
        "(ARRAY * FOO)",
    ] {
        let form = lisp.form(text);
        assert!(parse_type_specifier(&mut lisp.ctx, form).is_err(), "{text}");
    }
}

#[test]
fn values_survive_the_round_trip_through_the_object_layer() {
    let mut lisp = Lisp::new();
    for value in [
        Value::Nil,
        Value::True,
        Value::Integer(7),
        Value::Character(97),
        Value::String("ab".to_owned()),
        Value::Float(1.5_f64.to_bits()),
        Value::Ratio {
            numerator: -1,
            denominator: 2,
        },
        Value::Symbol("CAR".to_owned()),
        Value::Keyword("A".to_owned()),
    ] {
        let word = serialize_value(&mut lisp.ctx, &lisp.runtime, &value).unwrap();
        let spec = TypeSpecifier::Eql(value.clone());
        assert!(
            typep(&mut lisp.ctx, &lisp.runtime, word, &spec).unwrap(),
            "{value:?}"
        );
    }
    assert!(serialize_value(&mut lisp.ctx, &lisp.runtime, &Value::Opaque(1)).is_err());
}

#[test]
fn serializing_a_heap_value_reports_exhausted_storage() {
    let mut lisp = Lisp::new();
    for value in [
        Value::String("ab".to_owned()),
        Value::Float(1.5_f64.to_bits()),
        Value::Ratio {
            numerator: 1,
            denominator: 2,
        },
    ] {
        lisp.fail_allocation_after(0);
        let result = serialize_value(&mut lisp.ctx, &lisp.runtime, &value);
        lisp.fail_allocation_after(usize::MAX);
        assert!(
            matches!(result, Err(TypeError::Object(ObjectError::Storage(_)))),
            "{value:?}: {result:?}"
        );
    }
}

#[test]
fn an_endpoint_without_an_exact_value_leaves_the_range_undecided() {
    let mut lisp = Lisp::new();
    let above_fixnums = make_bignum_from_i128(&mut lisp.ctx, &lisp.runtime, 1 << 70).unwrap();
    let seven = Word::fixnum(7);
    let above_fixnums = HeapRootedWord::new(&lisp.ctx, above_fixnums.into()).unwrap();
    let large = make_ratio(&mut lisp.ctx, &lisp.runtime, above_fixnums.get(), seven).unwrap();
    let large = HeapRootedWord::new(&lisp.ctx, large.into()).unwrap();
    let small = make_ratio(&mut lisp.ctx, &lisp.runtime, seven, above_fixnums.get()).unwrap();
    let small = HeapRootedWord::new(&lisp.ctx, small.into()).unwrap();
    let real = lisp.atom("REAL");
    let mut specifiers = Vec::new();
    for endpoint in [large, small] {
        let tail = make_cons(&mut lisp.ctx, &lisp.runtime, endpoint.get(), Word::NIL).unwrap();
        let form = make_cons(&mut lisp.ctx, &lisp.runtime, real, tail).unwrap();
        specifiers.push(parse_type_specifier(&mut lisp.ctx, form).unwrap());
    }
    // The object layer makes no such ratio, but the public type admits it.
    for denominator in [0, -2] {
        let ratio = Value::Ratio {
            numerator: 1,
            denominator,
        };
        specifiers.push(TypeSpecifier::Eql(ratio.clone()));
        specifiers.push(TypeSpecifier::NumberRange {
            kind: NumberKind::Real,
            low: RealBound::Unbounded,
            high: RealBound::Exclusive(ratio),
        });
    }
    let integer = lisp.spec("INTEGER");
    for specifier in specifiers {
        assert_eq!(subtypep(&integer, &specifier), Ok(UNKNOWN), "{specifier:?}");
    }
}

#[test]
fn specifiers_read_with_a_runtime_keep_object_operands() {
    let mut lisp = Lisp::new();
    let form = lisp.form("(OR (MEMBER CAR :A) (EQL 1))");
    let spec = parse_type_specifier_with_runtime(&mut lisp.ctx, &lisp.runtime, form).unwrap();
    assert!(typep(&mut lisp.ctx, &lisp.runtime, Word::fixnum(1), &spec).unwrap());
    let car = lisp.atom("CAR");
    assert!(typep(&mut lisp.ctx, &lisp.runtime, car, &spec).unwrap());
}

#[test]
fn optional_positions_accept_omitted_and_wildcard_arguments() {
    let mut lisp = Lisp::new();
    for text in [
        "(REAL 0)",
        "(VECTOR)",
        "(VECTOR *)",
        "(ARRAY * *)",
        "(SIGNED-BYTE *)",
        "(SIGNED-BYTE 100)",
        "(SOMETHING 1)",
    ] {
        lisp.spec(text);
    }
    for text in ["(1 2)", "(STRING -1)", "(VECTOR T A)", "(EQL CAR CDR)"] {
        let form = lisp.form(text);
        assert!(parse_type_specifier(&mut lisp.ctx, form).is_err(), "{text}");
    }
}

#[test]
fn a_runtime_parse_keeps_unregistered_descriptors_and_rejects_a_non_symbol_head() {
    let mut lisp = Lisp::new();
    let name = lisp.atom("UNREGISTERED");
    for first in [Word::fixnum(1), name] {
        let vector =
            make_simple_vector(&mut lisp.ctx, &lisp.runtime, &[first, Word::NIL, Word::NIL])
                .unwrap();
        let spec = parse_type_specifier_with_runtime(&mut lisp.ctx, &lisp.runtime, vector);
        assert!(
            matches!(spec, Err(TypeError::InvalidSpecifier(_))),
            "{spec:?}"
        );
    }
    let form = lisp.form("(1 2)");
    let spec = parse_type_specifier_with_runtime(&mut lisp.ctx, &lisp.runtime, form);
    assert!(
        matches!(spec, Err(TypeError::InvalidSpecifier(_))),
        "{spec:?}"
    );
}

#[test]
fn a_rank_at_or_above_the_limit_is_rejected_instead_of_allocated() {
    let mut lisp = Lisp::new();
    lisp.spec("(ARRAY * 7)");
    for text in [
        "(ARRAY * 8)",
        "(ARRAY * 1000000000000000)",
        "(SIMPLE-ARRAY T (1 1 1 1 1 1 1 1))",
    ] {
        let form = lisp.form(text);
        assert!(parse_type_specifier(&mut lisp.ctx, form).is_err(), "{text}");
    }
}

#[test]
fn member_and_eql_tell_symbols_apart_by_identity() {
    let mut lisp = Lisp::new();
    let lower = lisp.atom("a");
    let upper = lisp.atom("A");
    let other = lisp.symbol("KEYWORD", "A");
    let spec = lisp.spec("(MEMBER A)");
    assert!(typep(&mut lisp.ctx, &lisp.runtime, upper, &spec).unwrap());
    assert!(!typep(&mut lisp.ctx, &lisp.runtime, lower, &spec).unwrap());
    assert!(!typep(&mut lisp.ctx, &lisp.runtime, other, &spec).unwrap());
    let lower_eql = lisp.spec("(EQL a)");
    let answer = subtypep(&lower_eql, &spec).unwrap();
    assert_eq!(answer, (false, true));
}

#[test]
fn member_operands_survive_a_collection_during_parsing() {
    let mut lisp = Lisp::new();
    // A stale word on the native stack would pin the symbol in place.
    let thread = lisp.ctx.thread_access();
    thread.set_conservative_scan_for_test(false);
    let symbol = lisp.atom("MOVABLE-SYMBOL");
    let symbol = HeapRootedWord::new(&lisp.ctx, symbol).unwrap();
    let form = lisp.form("(OR (EQL MOVABLE-SYMBOL) NOT-A-CLASS)");
    let form = HeapRootedWord::new(&lisp.ctx, form).unwrap();
    // Saved registers are scanned too, so the old address is kept inverted.
    let inverted = std::hint::black_box(!symbol.get().bits());
    // Looking `NOT-A-CLASS` up allocates, after the operand has been read.
    lisp.ctx.set_gc_stress(true);
    let spec = parse_type_specifier_with_runtime(&mut lisp.ctx, &lisp.runtime, form.get()).unwrap();
    lisp.ctx.set_gc_stress(false);
    // A register in the parser may have pinned the symbol until here.
    lisp.ctx.collect(true).unwrap();
    assert_ne!(!symbol.get().bits(), inverted, "the symbol did not move");
    assert!(typep(&mut lisp.ctx, &lisp.runtime, symbol.get(), &spec).unwrap());
}
