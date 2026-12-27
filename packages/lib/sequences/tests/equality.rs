//! Tests for the registered EQUAL and EQUALP builtins.

use std::collections::HashMap;

use ncl_arrays::{ArrayOptions, array_row_major_set, make_array};
use ncl_object::{
    ArrayElementType, FunctionObject, Runtime, ThreadContext, Word, make_simple_vector,
    make_specialized_array, make_string,
};

fn setup() -> (Runtime, ThreadContext, HashMap<String, FunctionObject>) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let functions = ["EQUAL", "EQUALP"]
        .into_iter()
        .map(|name| {
            let word = runtime
                .function(&mut ctx, "COMMON-LISP", name)
                .unwrap_or_else(|| panic!("missing builtin {name}"));
            (
                name.to_owned(),
                FunctionObject::try_from(word)
                    .unwrap_or_else(|_| panic!("{name} is not a function")),
            )
        })
        .collect();
    (runtime, ctx, functions)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    name: &str,
    args: &[Word],
) -> Word {
    let function = *functions
        .get(name)
        .unwrap_or_else(|| panic!("missing builtin {name}"));
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let rooted_args = roots.iter().map(|root| **root).collect::<Vec<_>>();
        runtime.call_builtin(ctx, function, &rooted_args)
    })
    .unwrap_or_else(|error| panic!("{name} failed: {error:?}"))
}

fn make_general_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dimensions: &[usize],
    element_type: ArrayElementType,
    fill_pointer: Option<usize>,
    values: &[Word],
) -> Word {
    let mut array = make_array(
        ctx,
        runtime,
        dimensions,
        ArrayOptions {
            element_type,
            initial_element: if matches!(element_type, ArrayElementType::Bit) {
                Word::fixnum(0)
            } else if matches!(
                element_type,
                ArrayElementType::Character | ArrayElementType::BaseChar
            ) {
                Word::character(0)
            } else {
                Word::NIL
            },
            adjustable: false,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap_or_else(|error| panic!("general array: {error:?}"));
    let root = ncl_object::push_root(ctx, &mut array);
    for (index, value) in values.iter().copied().enumerate() {
        array_row_major_set(ctx, array, index, value)
            .unwrap_or_else(|error| panic!("set row-major element: {error:?}"));
    }
    assert!(ncl_object::pop_root(ctx, root));
    array
}

#[test]
fn equalp_compares_active_elements_of_fill_pointer_vectors() {
    let (runtime, mut ctx, functions) = setup();
    let active_values = [1, 1, 1, 3, 5, 7].map(Word::fixnum);
    let capacity_values = [1, 1, 1, 3, 5, 7, 2, 6].map(Word::fixnum);
    let mut simple = make_simple_vector(&mut ctx, &runtime, &active_values)
        .unwrap_or_else(|error| panic!("simple vector: {error:?}"));
    let simple_root = ncl_object::push_root(&mut ctx, &mut simple);

    let mut active_vector = make_general_array(
        &mut ctx,
        &runtime,
        &[8],
        ArrayElementType::T,
        Some(active_values.len()),
        &capacity_values,
    );
    let active_root = ncl_object::push_root(&mut ctx, &mut active_vector);

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUALP",
            &[simple, active_vector],
        ),
        Word::TRUE
    );

    assert!(ncl_object::pop_root(&mut ctx, active_root));
    assert!(ncl_object::pop_root(&mut ctx, simple_root));
}

#[test]
fn equalp_requires_matching_fill_pointers_for_general_vectors() {
    let (runtime, mut ctx, functions) = setup();
    let capacity_values = [1, 1, 1, 3, 5, 7, 2, 6].map(Word::fixnum);
    let mut six_active = make_general_array(
        &mut ctx,
        &runtime,
        &[8],
        ArrayElementType::T,
        Some(6),
        &capacity_values,
    );
    let six_active_root = ncl_object::push_root(&mut ctx, &mut six_active);
    let mut five_active = make_general_array(
        &mut ctx,
        &runtime,
        &[8],
        ArrayElementType::T,
        Some(5),
        &capacity_values,
    );
    let five_active_root = ncl_object::push_root(&mut ctx, &mut five_active);

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUALP",
            &[six_active, five_active],
        ),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, five_active_root));
    assert!(ncl_object::pop_root(&mut ctx, six_active_root));
}

#[test]
fn equalp_requires_matching_dimensions_and_elements() {
    let (runtime, mut ctx, functions) = setup();
    let values = [1, 2, 3, 4, 5, 6].map(Word::fixnum);
    let mut vector = make_simple_vector(&mut ctx, &runtime, &values)
        .unwrap_or_else(|error| panic!("simple vector: {error:?}"));
    let vector_root = ncl_object::push_root(&mut ctx, &mut vector);
    let mut matrix = make_general_array(
        &mut ctx,
        &runtime,
        &[2, 3],
        ArrayElementType::T,
        None,
        &values,
    );
    let matrix_root = ncl_object::push_root(&mut ctx, &mut matrix);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUALP", &[vector, matrix]),
        Word::NIL
    );

    let different_values = [1, 2, 3, 4, 5, 0].map(Word::fixnum);
    let mut different = make_simple_vector(&mut ctx, &runtime, &different_values)
        .unwrap_or_else(|error| panic!("different simple vector: {error:?}"));
    let different_root = ncl_object::push_root(&mut ctx, &mut different);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUALP",
            &[vector, different],
        ),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, different_root));
    assert!(ncl_object::pop_root(&mut ctx, matrix_root));
    assert!(ncl_object::pop_root(&mut ctx, vector_root));
}

#[test]
fn equalp_compares_string_and_vector_arrays_case_insensitively() {
    let (runtime, mut ctx, functions) = setup();
    let mut string = make_string(&mut ctx, &runtime, &['F', 'o', 'O'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let string_root = ncl_object::push_root(&mut ctx, &mut string);
    let mut vector = make_simple_vector(
        &mut ctx,
        &runtime,
        &[
            Word::character(u32::from('f')),
            Word::character(u32::from('O')),
            Word::character(u32::from('o')),
        ],
    )
    .unwrap_or_else(|error| panic!("character vector: {error:?}"));
    let vector_root = ncl_object::push_root(&mut ctx, &mut vector);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUALP", &[string, vector]),
        Word::TRUE
    );

    assert!(ncl_object::pop_root(&mut ctx, vector_root));
    assert!(ncl_object::pop_root(&mut ctx, string_root));
}

#[test]
fn equal_compares_bit_vectors_element_by_element() {
    let (runtime, mut ctx, functions) = setup();
    let mut left = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(1), Word::fixnum(0), Word::fixnum(1)],
    )
    .unwrap_or_else(|error| panic!("left bit vector: {error:?}"));
    let left_root = ncl_object::push_root(&mut ctx, &mut left);
    let mut same = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(1), Word::fixnum(0), Word::fixnum(1)],
    )
    .unwrap_or_else(|error| panic!("matching bit vector: {error:?}"));
    let same_root = ncl_object::push_root(&mut ctx, &mut same);
    let mut different = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(1), Word::fixnum(1), Word::fixnum(1)],
    )
    .unwrap_or_else(|error| panic!("different bit vector: {error:?}"));
    let different_root = ncl_object::push_root(&mut ctx, &mut different);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[left, same]),
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[left, different]),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, different_root));
    assert!(ncl_object::pop_root(&mut ctx, same_root));
    assert!(ncl_object::pop_root(&mut ctx, left_root));
}

#[test]
fn equal_is_elementwise_only_for_general_bit_vectors() {
    let (runtime, mut ctx, functions) = setup();
    let left_values = [1, 0, 1, 0, 0].map(Word::fixnum);
    let right_values = [1, 0, 1, 1, 1].map(Word::fixnum);
    let mut left = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Bit,
        Some(3),
        &left_values,
    );
    let left_root = ncl_object::push_root(&mut ctx, &mut left);
    let mut right = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Bit,
        Some(3),
        &right_values,
    );
    let right_root = ncl_object::push_root(&mut ctx, &mut right);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[left, right]),
        Word::TRUE
    );

    let different_active_values = [1, 1, 1, 0, 0].map(Word::fixnum);
    let mut different_active = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Bit,
        Some(3),
        &different_active_values,
    );
    let different_active_root = ncl_object::push_root(&mut ctx, &mut different_active);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[left, different_active],
        ),
        Word::NIL
    );
    assert!(ncl_object::pop_root(&mut ctx, different_active_root));

    assert!(ncl_object::pop_root(&mut ctx, right_root));
    assert!(ncl_object::pop_root(&mut ctx, left_root));
}

#[test]
fn equal_compares_non_fill_pointer_bit_vectors_and_not_matrices() {
    let (runtime, mut ctx, functions) = setup();
    let plain_values = [1, 0, 1].map(Word::fixnum);
    let mut first_vector = make_general_array(
        &mut ctx,
        &runtime,
        &[3],
        ArrayElementType::Bit,
        None,
        &plain_values,
    );
    let first_vector_root = ncl_object::push_root(&mut ctx, &mut first_vector);
    let mut second_vector = make_general_array(
        &mut ctx,
        &runtime,
        &[3],
        ArrayElementType::Bit,
        None,
        &plain_values,
    );
    let second_vector_root = ncl_object::push_root(&mut ctx, &mut second_vector);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[first_vector, second_vector],
        ),
        Word::TRUE
    );
    assert!(ncl_object::pop_root(&mut ctx, second_vector_root));
    assert!(ncl_object::pop_root(&mut ctx, first_vector_root));

    let matrix_values = [1, 0, 1].map(Word::fixnum);
    let mut first_matrix = make_general_array(
        &mut ctx,
        &runtime,
        &[1, 3],
        ArrayElementType::Bit,
        None,
        &matrix_values,
    );
    let first_matrix_root = ncl_object::push_root(&mut ctx, &mut first_matrix);
    let mut second_matrix = make_general_array(
        &mut ctx,
        &runtime,
        &[1, 3],
        ArrayElementType::Bit,
        None,
        &matrix_values,
    );
    let second_matrix_root = ncl_object::push_root(&mut ctx, &mut second_matrix);

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[first_matrix, second_matrix],
        ),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, second_matrix_root));
    assert!(ncl_object::pop_root(&mut ctx, first_matrix_root));
}

#[test]
fn equal_compares_general_character_vectors_as_strings() {
    let (runtime, mut ctx, functions) = setup();
    let mut string = make_string(&mut ctx, &runtime, &['a', 'b', 'c'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let string_root = ncl_object::push_root(&mut ctx, &mut string);
    let matching_values =
        ['a', 'b', 'c', 'x', 'y'].map(|character| Word::character(u32::from(character)));
    let mut matching_array = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Character,
        Some(3),
        &matching_values,
    );
    let matching_root = ncl_object::push_root(&mut ctx, &mut matching_array);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[string, matching_array]
        ),
        Word::TRUE
    );

    let other_matching_values =
        ['a', 'b', 'c', 'p', 'q'].map(|character| Word::character(u32::from(character)));
    let mut other_matching_array = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Character,
        Some(3),
        &other_matching_values,
    );
    let other_matching_root = ncl_object::push_root(&mut ctx, &mut other_matching_array);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[matching_array, other_matching_array],
        ),
        Word::TRUE
    );

    let different_values =
        ['a', 'z', 'c', 'y', 'x'].map(|character| Word::character(u32::from(character)));
    let mut different_array = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Character,
        Some(3),
        &different_values,
    );
    let different_root = ncl_object::push_root(&mut ctx, &mut different_array);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[string, different_array],
        ),
        Word::NIL
    );

    let shorter_values =
        ['a', 'b', 'x', 'y', 'z'].map(|character| Word::character(u32::from(character)));
    let mut shorter_array = make_general_array(
        &mut ctx,
        &runtime,
        &[5],
        ArrayElementType::Character,
        Some(2),
        &shorter_values,
    );
    let shorter_root = ncl_object::push_root(&mut ctx, &mut shorter_array);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[string, shorter_array],
        ),
        Word::NIL
    );
    assert!(ncl_object::pop_root(&mut ctx, shorter_root));
    assert!(ncl_object::pop_root(&mut ctx, different_root));
    assert!(ncl_object::pop_root(&mut ctx, other_matching_root));
    assert!(ncl_object::pop_root(&mut ctx, matching_root));
    assert!(ncl_object::pop_root(&mut ctx, string_root));
}

#[test]
fn equal_does_not_descend_character_matrices() {
    let (runtime, mut ctx, functions) = setup();
    let matrix_values = ['a', 'b', 'c'].map(|character| Word::character(u32::from(character)));
    let mut first_matrix = make_general_array(
        &mut ctx,
        &runtime,
        &[1, 3],
        ArrayElementType::Character,
        None,
        &matrix_values,
    );
    let first_matrix_root = ncl_object::push_root(&mut ctx, &mut first_matrix);
    let mut second_matrix = make_general_array(
        &mut ctx,
        &runtime,
        &[1, 3],
        ArrayElementType::Character,
        None,
        &matrix_values,
    );
    let second_matrix_root = ncl_object::push_root(&mut ctx, &mut second_matrix);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[first_matrix, second_matrix],
        ),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, second_matrix_root));
    assert!(ncl_object::pop_root(&mut ctx, first_matrix_root));
}

#[test]
fn equal_uses_identity_for_other_general_arrays() {
    let (runtime, mut ctx, functions) = setup();
    let values = [Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)];
    let mut first =
        make_general_array(&mut ctx, &runtime, &[3], ArrayElementType::T, None, &values);
    let first_root = ncl_object::push_root(&mut ctx, &mut first);
    let mut second =
        make_general_array(&mut ctx, &runtime, &[3], ArrayElementType::T, None, &values);
    let second_root = ncl_object::push_root(&mut ctx, &mut second);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[first, second]),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, first_root));
}

/// Builds a structure `length` conses deep along the CDR or the CAR chain.
fn make_deep_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    length: usize,
    along_car: bool,
    end: Word,
) -> Word {
    (0..length).fold(end, |tail, _| {
        let (car, cdr) = if along_car {
            (tail, Word::NIL)
        } else {
            (Word::fixnum(1), tail)
        };
        ncl_object::make_cons(ctx, runtime, car, cdr)
            .unwrap_or_else(|error| panic!("cons: {error:?}"))
    })
}

#[test]
fn equal_and_equalp_have_no_length_or_nesting_limit() {
    let (runtime, mut ctx, functions) = setup();

    for length in [64, 65, 100_000] {
        for along_car in [false, true] {
            let mut first = make_deep_list(&mut ctx, &runtime, length, along_car, Word::NIL);
            let first_root = ncl_object::push_root(&mut ctx, &mut first);
            let mut same = make_deep_list(&mut ctx, &runtime, length, along_car, Word::NIL);
            let same_root = ncl_object::push_root(&mut ctx, &mut same);
            let mut other = make_deep_list(&mut ctx, &runtime, length, along_car, Word::TRUE);
            let other_root = ncl_object::push_root(&mut ctx, &mut other);

            for name in ["EQUAL", "EQUALP"] {
                assert_eq!(
                    call(&runtime, &mut ctx, &functions, name, &[first, same]),
                    Word::TRUE,
                    "{name} length {length} along_car {along_car}"
                );
                assert_eq!(
                    call(&runtime, &mut ctx, &functions, name, &[first, other]),
                    Word::NIL,
                    "{name} length {length} along_car {along_car}"
                );
            }

            assert!(ncl_object::pop_root(&mut ctx, other_root));
            assert!(ncl_object::pop_root(&mut ctx, same_root));
            assert!(ncl_object::pop_root(&mut ctx, first_root));
        }
    }
}

#[test]
fn equalp_has_no_vector_nesting_limit() {
    let (runtime, mut ctx, functions) = setup();
    let nest = |ctx: &mut ThreadContext, leaf: Word| {
        (0..100).fold(leaf, |element, _| {
            make_simple_vector(ctx, &runtime, &[element])
                .unwrap_or_else(|error| panic!("vector: {error:?}"))
        })
    };
    let mut first = nest(&mut ctx, Word::fixnum(1));
    let first_root = ncl_object::push_root(&mut ctx, &mut first);
    let mut same = nest(&mut ctx, Word::fixnum(1));
    let same_root = ncl_object::push_root(&mut ctx, &mut same);
    let mut other = nest(&mut ctx, Word::fixnum(2));
    let other_root = ncl_object::push_root(&mut ctx, &mut other);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUALP", &[first, same]),
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUALP", &[first, other]),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, other_root));
    assert!(ncl_object::pop_root(&mut ctx, same_root));
    assert!(ncl_object::pop_root(&mut ctx, first_root));
}

#[test]
fn equalp_compares_a_ratio_with_huge_parts_against_a_double() {
    let (runtime, mut ctx, functions) = setup();
    // 3 * 2^1100 / 2^1101
    let mut limbs = vec![0; 34];
    limbs.push(3 << 12);
    let numerator = ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &limbs)
        .unwrap_or_else(|error| panic!("numerator: {error:?}"))
        .into();
    limbs.truncate(34);
    limbs.push(1 << 13);
    let denominator = ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &limbs)
        .unwrap_or_else(|error| panic!("denominator: {error:?}"))
        .into();
    let ratio = ncl_object::make_ratio(&mut ctx, &runtime, numerator, denominator)
        .unwrap_or_else(|error| panic!("ratio: {error:?}"))
        .into();
    let double = ncl_object::make_double(&mut ctx, &runtime, 1.5)
        .unwrap_or_else(|error| panic!("double: {error:?}"))
        .into();

    let result = call(&runtime, &mut ctx, &functions, "EQUALP", &[ratio, double]);

    assert_eq!(result, Word::TRUE);
}

#[test]
fn equality_compares_numbers_of_one_representation_by_value() {
    let (runtime, mut ctx, functions) = setup();
    let mut numbers = Vec::new();
    for low in [1_u32, 1, 2] {
        let bignum: Word =
            ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &[0, 0, low])
                .unwrap_or_else(|error| panic!("bignum: {error:?}"))
                .into();
        let ratio: Word = ncl_object::make_ratio(
            &mut ctx,
            &runtime,
            Word::fixnum(i64::from(low == 2) * 2 + 1),
            Word::fixnum(4),
        )
        .unwrap_or_else(|error| panic!("ratio: {error:?}"))
        .into();
        let double: Word =
            ncl_object::make_double(&mut ctx, &runtime, if low == 1 { 1.5 } else { 2.5 })
                .unwrap_or_else(|error| panic!("double: {error:?}"))
                .into();
        let complex: Word = ncl_object::make_complex(
            &mut ctx,
            &runtime,
            Word::fixnum(1),
            Word::fixnum(if low == 1 { 2 } else { 3 }),
        )
        .unwrap_or_else(|error| panic!("complex: {error:?}"))
        .into();
        numbers.push([bignum, ratio, double, complex]);
    }

    let [first, copy, other]: [[Word; 4]; 3] = numbers
        .try_into()
        .unwrap_or_else(|_| panic!("three sets of numbers"));
    for ((left, same), different) in first.into_iter().zip(copy).zip(other) {
        for name in ["EQUAL", "EQUALP"] {
            assert_eq!(
                call(&runtime, &mut ctx, &functions, name, &[left, same]),
                Word::TRUE,
                "{name}"
            );
            assert_eq!(
                call(&runtime, &mut ctx, &functions, name, &[left, different]),
                Word::NIL,
                "{name}"
            );
        }
    }
}

#[test]
fn equalp_compares_complex_numbers_through_their_parts() {
    let (runtime, mut ctx, functions) = setup();
    let real: Word = ncl_object::make_complex(&mut ctx, &runtime, Word::fixnum(3), Word::fixnum(0))
        .unwrap_or_else(|error| panic!("complex: {error:?}"))
        .into();
    let same: Word = ncl_object::make_complex(&mut ctx, &runtime, Word::fixnum(3), Word::fixnum(0))
        .unwrap_or_else(|error| panic!("complex: {error:?}"))
        .into();

    for (left, right, expected) in [
        (real, same, Word::TRUE),
        (real, Word::fixnum(3), Word::TRUE),
        (Word::fixnum(3), real, Word::TRUE),
        (real, Word::fixnum(4), Word::NIL),
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, &functions, "EQUALP", &[left, right]),
            expected
        );
    }
}

#[test]
fn equalp_compares_numbers_without_rounding() {
    let (runtime, mut ctx, functions) = setup();
    let ctx = &mut ctx;
    let one = Word::fixnum(1);
    let bignum = |ctx: &mut ThreadContext, limbs: &[u32]| -> Word {
        ncl_object::make_bignum_from_limbs(ctx, &runtime, false, limbs)
            .unwrap_or_else(|error| panic!("bignum: {error:?}"))
            .into()
    };
    let ratio = |ctx: &mut ThreadContext, numerator: Word, denominator: Word| -> Word {
        ncl_object::make_ratio(ctx, &runtime, numerator, denominator)
            .unwrap_or_else(|error| panic!("ratio: {error:?}"))
            .into()
    };
    let double = |ctx: &mut ThreadContext, value: f64| -> Word {
        ncl_object::make_double(ctx, &runtime, value)
            .unwrap_or_else(|error| panic!("double: {error:?}"))
            .into()
    };
    let complex = |ctx: &mut ThreadContext, real: Word, imag: Word| -> Word {
        ncl_object::make_complex(ctx, &runtime, real, imag)
            .unwrap_or_else(|error| panic!("complex: {error:?}"))
            .into()
    };

    // 2^128 + 1 and 2^128 + 2 round to the same double.
    let first = bignum(ctx, &[1, 0, 0, 0, 1]);
    let same = bignum(ctx, &[1, 0, 0, 0, 1]);
    let other = bignum(ctx, &[2, 0, 0, 0, 1]);
    let first_inverse = ratio(ctx, one, first);
    let other_inverse = ratio(ctx, one, other);
    let first_complex = complex(ctx, first, one);
    let same_complex = complex(ctx, same, one);
    let other_complex = complex(ctx, other, one);
    let first_imaginary = complex(ctx, one, first);
    let other_imaginary = complex(ctx, one, other);
    // 2^-2048 rounds to zero.
    let mut limbs = vec![0; 64];
    limbs.push(1);
    let power = bignum(ctx, &limbs);
    let tiny = ratio(ctx, one, power);
    let tiny_imaginary = complex(ctx, one, tiny);
    let zero = double(ctx, 0.0);
    let zero_imaginary = complex(ctx, one, zero);
    let two_to_the_53 = double(ctx, 9_007_199_254_740_992.0);

    for (name, left, right, expected) in [
        ("same bignums", first, same, true),
        ("bignums", first, other, false),
        ("ratios", first_inverse, other_inverse, false),
        ("same complexes", first_complex, same_complex, true),
        ("real parts", first_complex, other_complex, false),
        ("imaginary parts", first_imaginary, other_imaginary, false),
        ("tiny ratio and zero", tiny, zero, false),
        ("tiny imaginary part", tiny_imaginary, one, false),
        ("zero imaginary part", zero_imaginary, one, true),
        (
            "equal double",
            Word::fixnum(9_007_199_254_740_992),
            two_to_the_53,
            true,
        ),
        (
            "nearest double",
            Word::fixnum(9_007_199_254_740_993),
            two_to_the_53,
            false,
        ),
    ] {
        for arguments in [[left, right], [right, left]] {
            assert_eq!(
                call(&runtime, ctx, &functions, "EQUALP", &arguments),
                if expected { Word::TRUE } else { Word::NIL },
                "{name}"
            );
        }
    }
}
