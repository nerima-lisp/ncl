//! Behavioral cases for finite-value and numeric type relations.

#![deny(
    unreachable_pub,
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::as_conversions
)]

use std::error::Error;

use ncl_hir::cl_type::{
    ArrayDimensions, ArrayType, BuiltinType, FunctionParameters, FunctionType, MemberValue,
    NumericBound, NumericDomain, NumericRange, NumericValue, SubtypeRelation, TypeArena,
};
use ncl_hir::ids::{CompilationUnitId, FormId};

const fn form(index: u32) -> FormId {
    FormId::new(CompilationUnitId::new(0), index)
}

#[test]
fn member_atoms_are_not_subtypes_of_not_atom() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(317))?;
    let symbol = ncl_hir::SymbolId::try_from_index(CompilationUnitId::new(0), 0)?;
    let atom = arena.named(BuiltinType::Atom)?;
    let not_atom = arena.complement(atom)?;
    for value in [
        MemberValue::Nil,
        MemberValue::True,
        MemberValue::Integer(5),
        MemberValue::SingleFloat(1.0_f32.to_bits()),
        MemberValue::DoubleFloat(1.0_f64.to_bits()),
        MemberValue::Symbol(symbol),
        MemberValue::Character('a'),
    ] {
        let member = arena.member(vec![value])?;
        assert_eq!(
            arena.subtype(member, atom)?,
            SubtypeRelation::Yes,
            "{value:?}"
        );
        assert_eq!(
            arena.subtype(member, not_atom)?,
            SubtypeRelation::No,
            "{value:?}"
        );
    }
    for (name, expected) in [
        (BuiltinType::Cons, SubtypeRelation::No),
        (BuiltinType::Array, SubtypeRelation::Yes),
        (BuiltinType::Function, SubtypeRelation::Yes),
    ] {
        let ty = arena.named(name)?;
        assert_eq!(arena.subtype(ty, atom)?, expected, "{name:?}");
    }
    Ok(())
}

#[test]
fn zero_range_requires_both_signed_zero_members() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(318))?;
    for (domain, bound, positive, negative) in [
        (
            NumericDomain::SingleFloat,
            NumericValue::SingleFloat(0.0_f32.to_bits()),
            MemberValue::SingleFloat(0.0_f32.to_bits()),
            MemberValue::SingleFloat((-0.0_f32).to_bits()),
        ),
        (
            NumericDomain::DoubleFloat,
            NumericValue::DoubleFloat(0.0_f64.to_bits()),
            MemberValue::DoubleFloat(0.0_f64.to_bits()),
            MemberValue::DoubleFloat((-0.0_f64).to_bits()),
        ),
    ] {
        let range = arena.numeric_range(NumericRange::new(
            domain,
            Some(NumericBound::inclusive(bound)),
            Some(NumericBound::inclusive(bound)),
        )?)?;
        let only_positive = arena.member(vec![positive])?;
        let only_negative = arena.member(vec![negative])?;
        let both = arena.member(vec![positive, negative])?;
        assert_eq!(arena.subtype(only_positive, range)?, SubtypeRelation::Yes);
        assert_eq!(arena.subtype(only_negative, range)?, SubtypeRelation::Yes);
        assert_eq!(arena.subtype(range, only_positive)?, SubtypeRelation::No);
        assert_eq!(arena.subtype(range, only_negative)?, SubtypeRelation::No);
        assert_eq!(arena.subtype(range, both)?, SubtypeRelation::Yes);
    }
    Ok(())
}

#[test]
fn unknown_member_and_array_relations_cannot_prove_complements() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(310))?;
    let member = arena.member(vec![MemberValue::Integer(5)])?;
    let fixnum = arena.named(BuiltinType::Fixnum)?;
    let integer = arena.named(BuiltinType::Integer)?;
    let not_fixnum = arena.complement(fixnum)?;
    let symbol = ncl_hir::SymbolId::try_from_index(CompilationUnitId::new(0), 0)?;
    let opaque = arena.opaque(symbol, [])?;
    let not_opaque = arena.complement(opaque)?;
    assert_eq!(arena.subtype(member, not_fixnum)?, SubtypeRelation::Unknown);
    assert_eq!(arena.subtype(member, not_opaque)?, SubtypeRelation::Unknown);
    let fixnum_array = arena.array(ArrayType {
        element_type: Some(fixnum),
        dimensions: ArrayDimensions::Any,
        simple: false,
    })?;
    let integer_array = arena.array(ArrayType {
        element_type: Some(integer),
        dimensions: ArrayDimensions::Any,
        simple: false,
    })?;
    assert_ne!(
        arena.subtype(fixnum_array, integer_array)?,
        SubtypeRelation::Yes
    );
    Ok(())
}

#[test]
fn unproved_range_and_universal_union_relations_are_unknown() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(311))?;
    let range = arena.numeric_range(NumericRange::new(
        NumericDomain::Integer,
        Some(NumericBound::inclusive(NumericValue::Integer(1))),
        Some(NumericBound::inclusive(NumericValue::Integer(2))),
    )?)?;
    let members = arena.member(vec![MemberValue::Integer(1), MemberValue::Integer(2)])?;
    assert_eq!(arena.subtype(range, members)?, SubtypeRelation::Unknown);
    let integer = arena.named(BuiltinType::Integer)?;
    let not_integer = arena.complement(integer)?;
    let union = arena.union([integer, not_integer])?;
    assert_ne!(arena.subtype(arena.any(), union)?, SubtypeRelation::No);
    Ok(())
}

#[test]
fn distinct_opaque_members_have_unknown_identity() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(313))?;
    let left = arena.member(vec![MemberValue::OpaqueObject {
        owner: CompilationUnitId::new(0),
        index: 1,
    }])?;
    let right = arena.member(vec![MemberValue::OpaqueObject {
        owner: CompilationUnitId::new(0),
        index: 2,
    }])?;
    assert_eq!(arena.subtype(left, right)?, SubtypeRelation::Unknown);
    assert_eq!(arena.subtype(right, left)?, SubtypeRelation::Unknown);
    Ok(())
}

#[test]
fn character_members_do_not_prove_character_subcategories() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(314))?;
    let character = arena.member(vec![MemberValue::Character('A')])?;
    for name in [
        BuiltinType::BaseChar,
        BuiltinType::StandardChar,
        BuiltinType::ExtendedChar,
    ] {
        let category = arena.named(name)?;
        assert_eq!(
            arena.subtype(character, category)?,
            SubtypeRelation::Unknown
        );
    }
    Ok(())
}

#[test]
fn float_member_signed_zero_has_distinct_identity() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(312))?;
    for (positive, negative) in [
        (
            MemberValue::SingleFloat(0.0_f32.to_bits()),
            MemberValue::SingleFloat((-0.0_f32).to_bits()),
        ),
        (
            MemberValue::DoubleFloat(0.0_f64.to_bits()),
            MemberValue::DoubleFloat((-0.0_f64).to_bits()),
        ),
    ] {
        assert!(!positive.eql(negative));
        let positive_type = arena.member(vec![positive])?;
        let negative_type = arena.member(vec![negative])?;
        assert_ne!(positive_type, negative_type);
        assert_eq!(
            arena.subtype(positive_type, negative_type)?,
            SubtypeRelation::No
        );
    }
    Ok(())
}

#[test]
fn single_float_member_cannot_prove_long_float_disjointness() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(315))?;
    let value = arena.member(vec![MemberValue::SingleFloat(1.0_f32.to_bits())])?;
    let long = arena.named(BuiltinType::LongFloat)?;
    let not_long = arena.complement(long)?;
    assert_eq!(arena.subtype(value, long)?, SubtypeRelation::Unknown);
    assert_eq!(arena.subtype(value, not_long)?, SubtypeRelation::Unknown);
    Ok(())
}

#[test]
fn double_float_member_cannot_prove_short_float_disjointness() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(316))?;
    let value = arena.member(vec![MemberValue::DoubleFloat(1.0_f64.to_bits())])?;
    let short = arena.named(BuiltinType::ShortFloat)?;
    let not_short = arena.complement(short)?;
    assert_eq!(arena.subtype(value, short)?, SubtypeRelation::Unknown);
    assert_eq!(arena.subtype(value, not_short)?, SubtypeRelation::Unknown);
    Ok(())
}

#[test]
fn float_member_types_compare_eql_values_and_keep_formats_distinct() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(300))?;
    let positive_zero = arena.member(vec![MemberValue::SingleFloat(0.0_f32.to_bits())])?;
    let negative_zero = arena.member(vec![MemberValue::SingleFloat((-0.0_f32).to_bits())])?;
    let same_value = arena.member(vec![MemberValue::SingleFloat(0.0_f32.to_bits())])?;
    let one = arena.member(vec![MemberValue::SingleFloat(1.0_f32.to_bits())])?;
    let double_zero = arena.member(vec![MemberValue::DoubleFloat(0.0_f64.to_bits())])?;
    let not_one = arena.complement(one)?;
    let not_double_zero = arena.complement(double_zero)?;
    let not_same_value = arena.complement(same_value)?;

    // CLHS MEMBER compares values by EQL; EQL distinguishes float formats.
    // CLHS HyperSpec Body/t_member
    // CLHS HyperSpec Body/t_eql
    assert_ne!(positive_zero, negative_zero);
    assert_eq!(
        arena.subtype(positive_zero, negative_zero)?,
        SubtypeRelation::No
    );
    assert_eq!(arena.subtype(positive_zero, not_one)?, SubtypeRelation::Yes);
    assert_eq!(
        arena.subtype(positive_zero, not_same_value)?,
        SubtypeRelation::No
    );
    assert_eq!(
        arena.subtype(positive_zero, not_double_zero)?,
        SubtypeRelation::Yes
    );
    assert_eq!(
        arena.subtype(positive_zero, double_zero)?,
        SubtypeRelation::No
    );
    Ok(())
}

#[test]
fn finite_numeric_members_do_not_match_cons_array_or_function_objects() -> Result<(), Box<dyn Error>>
{
    let mut arena = TypeArena::new(form(301))?;
    let integer = arena.named(BuiltinType::Integer)?;
    let any = arena.any();
    let nil = arena.named(BuiltinType::Null)?;
    let integer_member = arena.member(vec![MemberValue::Integer(7)])?;
    let opaque_member = arena.member(vec![MemberValue::OpaqueObject {
        owner: CompilationUnitId::new(0),
        index: 4,
    }])?;
    let cons = arena.cons(any, nil)?;
    let array = arena.array(ArrayType {
        element_type: Some(integer),
        dimensions: ArrayDimensions::Any,
        simple: false,
    })?;
    let function = arena.function(FunctionType {
        parameters: FunctionParameters::Any,
        returns: any,
    })?;

    // CLHS defines these object type families; an opaque member's structure is not modeled by HIR.
    // CLHS HyperSpec Body/04_bc
    // docs/src/design/hir.md:132-136
    for structural_type in [cons, array, function] {
        assert_eq!(
            arena.subtype(integer_member, structural_type)?,
            SubtypeRelation::Unknown
        );
        assert_eq!(
            arena.subtype(opaque_member, structural_type)?,
            SubtypeRelation::Unknown
        );
    }
    Ok(())
}

#[test]
fn signed_integer_interval_limits_preserve_exclusive_and_inclusive_endpoints()
-> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(302))?;
    let low = arena.numeric_range(NumericRange::new(
        NumericDomain::Integer,
        Some(NumericBound::exclusive(NumericValue::Integer(i64::MIN))),
        Some(NumericBound::inclusive(NumericValue::Integer(i64::MIN + 1))),
    )?)?;
    let low_member = arena.member(vec![MemberValue::Integer(i64::MIN + 1)])?;
    let low_excluded = arena.member(vec![MemberValue::Integer(i64::MIN)])?;
    let high = arena.numeric_range(NumericRange::new(
        NumericDomain::Integer,
        Some(NumericBound::inclusive(NumericValue::Integer(i64::MAX - 1))),
        Some(NumericBound::exclusive(NumericValue::Integer(i64::MAX))),
    )?)?;
    let high_member = arena.member(vec![MemberValue::Integer(i64::MAX - 1)])?;
    let high_excluded = arena.member(vec![MemberValue::Integer(i64::MAX)])?;

    // CLHS INTEGER interval designators include or exclude each stated endpoint.
    // CLHS HyperSpec Body/04_bc
    assert_eq!(arena.subtype(low_member, low)?, SubtypeRelation::Yes);
    assert_eq!(arena.subtype(low_excluded, low)?, SubtypeRelation::No);
    assert_eq!(arena.subtype(low, low_member)?, SubtypeRelation::Yes);
    assert_eq!(arena.subtype(high_member, high)?, SubtypeRelation::Yes);
    assert_eq!(arena.subtype(high_excluded, high)?, SubtypeRelation::No);
    assert_eq!(arena.subtype(high, high_member)?, SubtypeRelation::Yes);
    Ok(())
}

#[test]
fn integer_ranges_leave_unclassified_character_relations_unknown() -> Result<(), Box<dyn Error>> {
    let mut arena = TypeArena::new(form(303))?;
    let character = arena.named(BuiltinType::Character)?;
    let integer_range = arena.numeric_range(NumericRange::new(
        NumericDomain::Integer,
        Some(NumericBound::inclusive(NumericValue::Integer(1))),
        Some(NumericBound::inclusive(NumericValue::Integer(10))),
    )?)?;

    // CLHS distinguishes numeric and character type specifiers. The HIR lattice
    // preserves an unknown relation when no rule proves either direction.
    // CLHS HyperSpec Body/04_bc
    // docs/src/design/hir.md:132-136
    assert_eq!(
        arena.subtype(integer_range, character)?,
        SubtypeRelation::Unknown
    );
    assert_eq!(
        arena.subtype(character, integer_range)?,
        SubtypeRelation::Unknown
    );
    Ok(())
}
