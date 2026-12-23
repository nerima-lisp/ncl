//! Integration tests for typed object wrappers and error contracts.

use ncl_object::{
    ArithmeticError, CellError, Character, CodeObject, Cons, ControlError, FileError, Fixnum,
    LispError, ObjectError, ObjectErrorKind, ObjectRef, ObjectType, Package, PackageError,
    ProgramError, StreamError, TypeError, Word, WordView, classify,
};
use ncl_sys::StorageCondition;

#[test]
fn word_view_round_trips_existing_object_ref_values() {
    for reference in [
        ObjectRef::Fixnum(7),
        ObjectRef::Character(65),
        ObjectRef::Immediate(Word::TRUE),
    ] {
        let view = WordView::from(reference);
        assert_eq!(
            view.as_word(),
            match reference {
                ObjectRef::Fixnum(value) => Word::fixnum(value),
                ObjectRef::Character(value) => Word::character(value),
                ObjectRef::Immediate(value) => value,
                _ => unreachable!(),
            }
        );
    }
}

#[test]
fn word_view_round_trips_every_heap_object_ref_variant() {
    let word = Word::fixnum(7);
    let cases = [
        (ObjectRef::Cons(word), word),
        (ObjectRef::Symbol(word), word),
        (ObjectRef::HashTable(word), word),
        (ObjectRef::String(word), word),
        (ObjectRef::SimpleVector(word), word),
        (ObjectRef::SpecializedArray(word), word),
        (ObjectRef::Array(word), word),
        (ObjectRef::Function(word), word),
        (ObjectRef::Closure(word), word),
        (ObjectRef::Instance(word), word),
        (ObjectRef::Structure(word), word),
        (ObjectRef::Bignum(word), word),
        (ObjectRef::Ratio(word), word),
        (ObjectRef::DoubleFloat(word), word),
        (ObjectRef::Complex(word), word),
        (ObjectRef::Package(word), word),
        (ObjectRef::Readtable(word), word),
        (ObjectRef::Stream(word), word),
        (ObjectRef::Code(word), word),
        (ObjectRef::Other { word, widetag: 1 }, word),
        (
            ObjectRef::Other {
                word: Word::TRUE,
                widetag: 0,
            },
            Word::TRUE,
        ),
        (ObjectRef::Immediate(Word::TRUE), Word::TRUE),
    ];

    for (reference, expected) in cases {
        assert_eq!(WordView::from(reference).as_word(), expected);
    }
}

#[test]
fn error_kind_preserves_existing_object_error_values() {
    assert_eq!(ObjectError::TypeError.kind(), ObjectErrorKind::Type);
    assert_eq!(
        ObjectError::ForwardingViolation.kind(),
        ObjectErrorKind::ForwardingViolation
    );
    assert_eq!(
        ObjectError::Storage(StorageCondition::ThreadNotRegistered).kind(),
        ObjectErrorKind::Storage(StorageCondition::ThreadNotRegistered)
    );
    assert_eq!(ObjectError::Layout.kind(), ObjectErrorKind::Layout);
    assert_eq!(ObjectError::Unbound.kind(), ObjectErrorKind::Unbound);
    assert_eq!(
        ObjectError::UndefinedFunction.kind(),
        ObjectErrorKind::UndefinedFunction
    );
    assert_eq!(
        ObjectError::NonLocalExit.kind(),
        ObjectErrorKind::NonLocalExit
    );
    assert_eq!(
        ObjectError::RootStackCorrupted.kind(),
        ObjectErrorKind::RootStackCorrupted
    );
    assert_eq!(
        ObjectError::Unsupported.kind(),
        ObjectErrorKind::Unsupported
    );
    assert_eq!(
        ObjectError::PackageConflict.kind(),
        ObjectErrorKind::PackageConflict
    );
    assert_eq!(
        ObjectError::ControlError.kind(),
        ObjectErrorKind::ControlError
    );
}

#[test]
fn object_type_names_match_common_lisp_type_names() {
    let cases = [
        (ObjectType::Fixnum, "fixnum"),
        (ObjectType::Character, "character"),
        (ObjectType::Cons, "cons"),
        (ObjectType::Symbol, "symbol"),
        (ObjectType::String, "string"),
        (ObjectType::SimpleVector, "simple-vector"),
        (ObjectType::SpecializedArray, "specialized-array"),
        (ObjectType::Array, "array"),
        (ObjectType::HashTable, "hash-table"),
        (ObjectType::Function, "function"),
        (ObjectType::Closure, "closure"),
        (ObjectType::Instance, "instance"),
        (ObjectType::Structure, "structure-object"),
        (ObjectType::Bignum, "bignum"),
        (ObjectType::Ratio, "ratio"),
        (ObjectType::DoubleFloat, "double-float"),
        (ObjectType::Complex, "complex"),
        (ObjectType::Package, "package"),
        (ObjectType::Readtable, "readtable"),
        (ObjectType::Sequence, "sequence"),
        (ObjectType::Stream, "stream"),
        (ObjectType::Code, "code"),
    ];

    for (object_type, expected_name) in cases {
        assert_eq!(object_type.name(), expected_name);
    }
}

#[test]
fn type_error_display_names_the_expected_type_and_datum() {
    let error = TypeError {
        datum: Word::fixnum(3),
        expected: ObjectType::Character,
    };

    assert_eq!(error.to_string(), "expected Character, got Fixnum(3)");
}

#[test]
fn classify_can_be_adapted_without_changing_the_abi() {
    let reference = classify(Word::fixnum(3));
    assert_eq!(WordView::from(reference).as_word(), Word::fixnum(3));
}

#[test]
fn heap_views_use_named_word_constructors() {
    let word = Word::fixnum(7);

    assert_eq!(Cons::from_word(word).as_word(), word);
    assert_eq!(Package::from_word(word).as_word(), word);
    assert_eq!(CodeObject::from_word(word).as_word(), word);
}

#[test]
fn typed_conversion_reports_datum_and_expected_type() {
    let Err(error) = WordView::try_from_word(Word::NIL, ObjectType::Character) else {
        panic!("NIL is not a character");
    };
    assert_eq!(error.datum, Word::NIL);
    assert_eq!(error.expected, ObjectType::Character);
}

#[test]
fn fixnum_and_character_views_validate_and_round_trip() {
    for value in [0, 1, 520, -1, i64::MAX / 2] {
        let fixnum =
            Fixnum::try_from_word(Word::fixnum(value)).unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(fixnum.value(), value);
        assert_eq!(fixnum.as_word(), Word::fixnum(value));
    }
    assert_eq!(
        Fixnum::try_from_word(Word::character(65)),
        Err(TypeError {
            datum: Word::character(65),
            expected: ObjectType::Fixnum,
        })
    );

    let character = Character::try_from_word(Word::character(0x03bb))
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(character.value(), 0x03bb);
    assert_eq!(character.as_word(), Word::character(0x03bb));
    assert_eq!(
        Character::try_from_word(Word::fixnum(65)),
        Err(TypeError {
            datum: Word::fixnum(65),
            expected: ObjectType::Character,
        })
    );
    for value in [65, 0x10_FFFF] {
        let character = Character::try_from_word(Word::character(value))
            .unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(character.value(), value);
        assert_eq!(character.as_word(), Word::character(value));
    }
}

#[test]
fn word_view_union_preserves_fixnum_character_and_immediate_cases() {
    let cases = [
        (Word::fixnum(3), WordView::Fixnum(3)),
        (Word::character(65), WordView::Character(65)),
        // check-added-lines: allow(unbound) the unbound marker is an immediate word
        (Word::UNBOUND, WordView::Immediate(Word::UNBOUND)),
    ];
    for (word, expected) in cases {
        assert_eq!(
            WordView::try_from_word(word, ObjectType::Fixnum),
            if matches!(expected, WordView::Fixnum(_)) {
                Ok(expected)
            } else {
                Err(TypeError {
                    datum: word,
                    expected: ObjectType::Fixnum,
                })
            }
        );
        assert_eq!(WordView::from(classify(word)), expected);
        assert_eq!(expected.as_word(), word);
    }
    let true_view = WordView::from(classify(Word::TRUE));
    assert!(matches!(true_view, WordView::Symbol(_)), "{true_view:?}");
    assert_eq!(true_view.as_word(), Word::TRUE);
}

#[test]
fn lisp_error_variants_preserve_their_payloads() {
    let errors = [
        LispError::TypeError {
            datum: Word::NIL,
            expected: ObjectType::Character,
        },
        LispError::ProgramError(ProgramError::UnknownKeyword),
        LispError::ArithmeticError(ArithmeticError::DivisionByZero),
        LispError::ControlError(ControlError::Throw),
        LispError::CellError(CellError::UnboundVariable { name: Word::NIL }),
        LispError::PackageError(PackageError::NotFound),
        LispError::StreamError(StreamError::Closed),
        LispError::EndOfFile,
        LispError::FileError(FileError::NotFound),
        LispError::Object(ObjectError::Unbound),
    ];
    assert_eq!(errors.len(), 10);
    assert_eq!(
        LispError::from(TypeError {
            datum: Word::NIL,
            expected: ObjectType::Character
        }),
        errors[0]
    );
    assert_eq!(LispError::from(ObjectError::Unbound), errors[9]);
}
