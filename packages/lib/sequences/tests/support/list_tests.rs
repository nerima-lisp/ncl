use super::*;
use crate::tests_support::Must;

#[test]
fn empty_list_sequence_has_no_elements() {
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => panic!("Runtime::new failed: {error:?}"),
    };
    let mut ctx = ThreadContext::new();
    if let Err(error) = ctx.register(&runtime) {
        panic!("ThreadContext::register failed: {error:?}");
    }
    let sequence = Sequence::List(List::Nil);

    let length = match sequence_length(&ctx, sequence) {
        Ok(length) => length,
        Err(error) => panic!("sequence_length failed: {error:?}"),
    };
    assert_eq!(length, 0);
    assert!(sequence_elt(&ctx, sequence, Word::fixnum(0)).is_err());
}

#[test]
fn string_sequence_conversion_validates_word_character() {
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => panic!("Runtime::new failed: {error:?}"),
    };
    let mut ctx = ThreadContext::new();
    if let Err(error) = ctx.register(&runtime) {
        panic!("ThreadContext::register failed: {error:?}");
    }
    let marker = Sequence::String(ncl_object::StringObject::from_word(Word::NIL));
    let string = match sequence_result(
        &mut ctx,
        &runtime,
        marker,
        &[Word::character(u32::from('λ'))],
    ) {
        Ok(string) => string,
        Err(error) => panic!("sequence_result failed: {error:?}"),
    };
    let character = match ncl_object::string_ref(&ctx, string, 0) {
        Ok(character) => character,
        Err(error) => panic!("string_ref failed: {error:?}"),
    };
    assert_eq!(character, 'λ');
    assert!(sequence_result(&mut ctx, &runtime, marker, &[Word::fixnum(65)]).is_err());
}

#[test]
fn bit_vector_length_and_subseq_preserve_bits() {
    let runtime = Runtime::new().must("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).must("register");
    let empty = ncl_object::make_specialized_array(
        &mut ctx,
        &runtime,
        ncl_object::ArrayElementType::Bit,
        &[],
    )
    .must("empty");
    let empty = super::super::sequence_value(&ctx, empty).must("sequence");
    assert_eq!(sequence_length(&ctx, empty).must("length"), 0);
    let bits = ncl_object::make_specialized_array(
        &mut ctx,
        &runtime,
        ncl_object::ArrayElementType::Bit,
        &[Word::fixnum(1), Word::fixnum(0), Word::fixnum(1)],
    )
    .must("bits");
    let bits = super::super::sequence_value(&ctx, bits).must("sequence");
    assert_eq!(sequence_length(&ctx, bits).must("length"), 3);
    let result = sequence_subseq(
        &mut ctx,
        &runtime,
        bits,
        Word::fixnum(0),
        Some(Word::fixnum(1)),
    )
    .must("subseq");
    assert_eq!(
        ncl_object::specialized_array_element_type(&ctx, result).must("type"),
        ncl_object::ArrayElementType::Bit
    );
    assert_eq!(
        ncl_object::specialized_array_ref(&ctx, result, 0).must("bit"),
        Word::fixnum(1)
    );
}

#[test]
fn bit_vector_uses_fill_pointer_and_rejects_other_arrays() {
    let runtime = Runtime::new().must("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).must("register");
    let vector = ncl_arrays::make_array(
        &mut ctx,
        &runtime,
        &[4],
        ncl_arrays::ArrayOptions {
            element_type: ncl_object::ArrayElementType::Bit,
            initial_element: Word::fixnum(1),
            adjustable: true,
            fill_pointer: Some(2),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .must("vector");
    let sequence = super::super::sequence_value(&ctx, vector).must("sequence");
    assert_eq!(sequence_length(&ctx, sequence).must("length"), 2);
    assert!(sequence_elt(&ctx, sequence, Word::fixnum(2)).is_err());
    let matrix = ncl_arrays::make_array(
        &mut ctx,
        &runtime,
        &[2, 2],
        ncl_arrays::ArrayOptions {
            element_type: ncl_object::ArrayElementType::Bit,
            initial_element: Word::fixnum(0),
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .must("matrix");
    assert!(super::super::sequence_value(&ctx, matrix).is_err());
}

#[test]
fn malformed_list_and_indices_return_type_errors() {
    let runtime = Runtime::new().must("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).must("register");
    let dotted = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
        .must("dotted list");
    let sequence = Sequence::List(List::Cons(ncl_object::Cons::from_word(dotted)));
    assert_eq!(sequence_length(&ctx, sequence), Err(ObjectError::TypeError));
    assert_eq!(
        sequence_elt(&ctx, sequence, Word::fixnum(0)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_copy(&mut ctx, &runtime, sequence),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_reverse(&mut ctx, &runtime, sequence),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_subseq(&mut ctx, &runtime, sequence, Word::fixnum(0), None),
        Err(ObjectError::TypeError)
    );

    let empty = Sequence::List(List::Nil);
    assert_eq!(
        sequence_elt(&ctx, empty, Word::NIL),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_elt(&ctx, empty, Word::fixnum(-1)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_subseq(&mut ctx, &runtime, empty, Word::NIL, None),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_subseq(&mut ctx, &runtime, empty, Word::fixnum(-1), None),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_subseq(&mut ctx, &runtime, empty, Word::fixnum(0), Some(Word::NIL)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        sequence_subseq(
            &mut ctx,
            &runtime,
            empty,
            Word::fixnum(0),
            Some(Word::fixnum(-1))
        ),
        Err(ObjectError::TypeError)
    );
}
