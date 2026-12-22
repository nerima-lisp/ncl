use super::*;

use super::defstruct_option_shape_tests::{Datum, L, S, defined_after};
use Datum::Keyword as K;

fn number(value: i64) -> Datum<'static> {
    Datum::Word(Word::fixnum(value))
}

fn list_type() -> [Datum<'static>; 2] {
    [K("TYPE"), S("LIST")]
}

#[test]
fn sequence_structures_define_no_predicate_unless_named() -> Result<(), ObjectError> {
    let list = list_type();
    for representation in [S("LIST"), S("VECTOR"), S("STRUCTURE")] {
        let option = [K("TYPE"), representation];
        let header = [S("S"), L(&option)];
        let names = defined_after(&[], &[L(&header), S("X")])?;
        assert!(names.contains(&"MAKE-S".to_owned()));
        assert_eq!(
            names.contains(&"S-P".to_owned()),
            matches!(representation, Datum::Symbol("STRUCTURE"))
        );
    }
    for vector in [S("LIST"), S("VECTOR")] {
        let option = [K("TYPE"), vector];
        let header = [S("S"), L(&option), K("NAMED")];
        let names = defined_after(&[], &[L(&header), S("X")])?;
        assert!(names.contains(&"S-P".to_owned()));
        let disabled = [K("PREDICATE"), Datum::Word(Word::NIL)];
        let header = [S("S"), L(&option), K("NAMED"), L(&disabled)];
        assert!(!defined_after(&[], &[L(&header), S("X")])?.contains(&"S-P".to_owned()));
    }
    let header = [S("S"), L(&list), K("COPIER")];
    let names = defined_after(&[], &[L(&header), S("X")])?;
    assert_eq!(names, ["COPY-S", "MAKE-S", "S-X"]);
    Ok(())
}

#[test]
fn sequence_structures_accept_element_types_offsets_and_boa() -> Result<(), ObjectError> {
    for element in [S("BIT"), S("T"), S("*"), Datum::Word(Word::TRUE)] {
        let specifier = [S("VECTOR"), element];
        let option = [K("TYPE"), L(&specifier)];
        let offset = [K("INITIAL-OFFSET"), number(2)];
        let lambda = [S("Y")];
        let constructor = [K("CONSTRUCTOR"), S("BUILD"), L(&lambda)];
        let header = [S("S"), L(&option), L(&offset), L(&constructor)];
        let read_only = [S("Y"), number(0), K("READ-ONLY"), Datum::Word(Word::TRUE)];
        let names = defined_after(&[], &[L(&header), S("X"), L(&read_only)])?;
        assert_eq!(names, ["BUILD", "COPY-S", "S-X", "S-Y"]);
    }
    Ok(())
}

#[test]
fn sequence_structures_include_their_parent_slots() -> Result<(), ObjectError> {
    let list = list_type();
    let parent_header = [S("P"), L(&list)];
    let parent = [L(&parent_header), S("A"), S("B")];
    let include = [K("INCLUDE"), S("P"), L(&[S("A"), Datum::Word(Word::TRUE)])];
    let header = [S("S"), L(&list), L(&include)];
    let names = defined_after(&[&parent], &[L(&header), S("C")])?;
    assert_eq!(names, ["COPY-S", "MAKE-S", "S-A", "S-B", "S-C"]);
    Ok(())
}

#[test]
fn invalid_sequence_structures_are_rejected() {
    let list = list_type();
    let parent_header = [S("P"), L(&list)];
    let parent = [L(&parent_header), S("A")];
    let standard = [S("Q"), S("A")];
    let vector = [K("TYPE"), S("VECTOR")];
    let cases: &[&[Datum<'_>]] = &[
        &[K("INITIAL-OFFSET"), number(1)],
        &[K("INITIAL-OFFSET"), number(-1)],
        &[K("INITIAL-OFFSET"), S("X")],
        &[K("NAMED"), number(1)],
        &[K("TYPE"), L(&[S("VECTOR")])],
        &[K("TYPE"), L(&[S("LIST"), S("T")])],
        &[K("INCLUDE"), S("P")],
    ];
    for option in cases {
        let header = [S("S"), L(option)];
        assert!(defined_after(&[&parent], &[L(&header)]).is_err());
    }
    let named_predicate = [K("PREDICATE"), S("S-IS")];
    let print_function = [K("PRINT-FUNCTION"), S("SHOW")];
    let include_standard = [K("INCLUDE"), S("Q")];
    let include_other_kind = [K("INCLUDE"), S("P")];
    for header in [
        [S("S"), L(&list), L(&named_predicate)],
        [S("S"), L(&list), L(&print_function)],
        [S("S"), L(&list), L(&include_standard)],
        [S("S"), L(&vector), L(&include_other_kind)],
    ] {
        assert!(defined_after(&[&parent, &standard], &[L(&header)]).is_err());
    }
    // Redefining a sequence structure as a class forgets its layout.
    let redefined = [S("P"), S("A")];
    let header = [S("S"), L(&list), L(&include_other_kind)];
    assert!(defined_after(&[&parent, &redefined], &[L(&header)]).is_err());
}
