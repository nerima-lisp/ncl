use super::*;

use super::defstruct_option_shape_tests::{
    Datum, L, S, defined_after, expansions, expansions_after_rejected,
};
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

#[test]
fn boa_parameters_without_defaults_take_the_slot_initform() -> Result<(), ObjectError> {
    let supplied = [S("B")];
    let lambda = [
        S("R"),
        S("&OPTIONAL"),
        S("A"),
        L(&supplied),
        S("OTHER"),
        S("&REST"),
        S("MORE"),
        S("&KEY"),
        S("C"),
        L(&[S("D"), number(9)]),
        S("&AUX"),
        L(&[S("E"), number(7)]),
        S("F"),
    ];
    let constructor = [K("CONSTRUCTOR"), S("BUILD"), L(&lambda)];
    let header = [S("S"), L(&constructor)];
    let slot = |name| [S(name), number(1)];
    let slots = ["A", "B", "C", "D", "E", "F"].map(slot);
    let mut tail = vec![L(&header), S("R")];
    tail.extend(slots.iter().map(|slot| L(slot)));
    let built = expansions("DEFUN", &[], &tail)?
        .into_iter()
        .find(|(name, _)| name == "BUILD")
        .ok_or(ObjectError::Layout)?;
    assert_eq!(
        built.1,
        "(R &OPTIONAL (A 1) (B 1) OTHER &REST MORE &KEY (C 1) (D 9) &AUX (E 7) F)"
    );
    Ok(())
}

#[test]
fn overriding_a_read_only_slot_keeps_it_read_only() -> Result<(), ObjectError> {
    let read_only = [S("A"), number(1), K("READ-ONLY"), Datum::Word(Word::TRUE)];
    let representations: [&[Datum<'_>]; 2] = [&[K("PREDICATE")], &[K("TYPE"), S("LIST")]];
    for representation in representations {
        let parent_header = [S("P"), L(representation)];
        let parent = [L(&parent_header), L(&read_only), S("B")];
        let include = [K("INCLUDE"), S("P"), L(&[S("A"), number(2)])];
        let header = [S("S"), L(representation), L(&include)];
        let writers = expansions("DEFSETF", &[&parent], &[L(&header)])?
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        assert_eq!(writers, ["S-B"]);
    }
    Ok(())
}

#[test]
fn uninterned_symbols_name_the_generated_functions() -> Result<(), ObjectError> {
    let conc_name = [K("CONC-NAME"), Datum::Uninterned("Y-")];
    let header = [S("S"), L(&conc_name)];
    let names = defined_after(&[], &[L(&header), S("X")])?;
    assert_eq!(names, ["COPY-S", "MAKE-S", "S-P", "Y-X"]);
    Ok(())
}

#[test]
fn sequence_structures_reject_duplicate_and_unknown_slots() {
    let list = list_type();
    let parent_header = [S("P"), L(&list)];
    let parent = [L(&parent_header), S("A")];
    let header = [S("S"), L(&list)];
    assert!(defined_after(&[], &[L(&header), S("A"), S("A")]).is_err());
    let include = [K("INCLUDE"), S("P")];
    let child = [S("S"), L(&list), L(&include)];
    assert!(defined_after(&[&parent], &[L(&child), S("A")]).is_err());
    let unknown = [K("INCLUDE"), S("P"), L(&[S("Z"), number(1)])];
    let child = [S("S"), L(&list), L(&unknown)];
    assert!(defined_after(&[&parent], &[L(&child), S("B")]).is_err());
}

#[test]
fn a_failed_redefinition_keeps_the_sequence_layout() {
    let list = list_type();
    let parent_header = [S("P"), L(&list)];
    let parent = [L(&parent_header), S("A")];
    let include = [K("INCLUDE"), S("P")];
    let child = [S("S"), L(&list), L(&include)];
    // Each redefinition fails at a different stage of the expansion.
    let missing = [K("INCLUDE"), S("NOPE")];
    let predicate = [K("PREDICATE"), S("PP")];
    let constructor = [K("CONSTRUCTOR"), S("BUILD"), number(5)];
    let rejected: [(&str, &[Datum<'_>]); 4] = [
        ("class, missing parent", &[S("P"), L(&missing)]),
        ("class, bad constructor", &[S("P"), L(&constructor)]),
        (
            "sequence, unnamed predicate",
            &[S("P"), L(&list), L(&predicate)],
        ),
        (
            "sequence, bad constructor",
            &[S("P"), L(&list), L(&constructor)],
        ),
    ];
    let mut forgetful_stages = Vec::new();
    for (stage, header) in rejected {
        let broken = [L(header), S("X")];
        let tail = [L(&child), S("B")];
        let kept = expansions_after_rejected("DEFUN", &[&parent], &[&broken], &tail)
            .is_ok_and(|functions| functions.iter().any(|(name, _)| name == "S-A"));
        if !kept {
            forgetful_stages.push(stage);
        }
    }
    assert_eq!(forgetful_stages, Vec::<&str>::new());
}
