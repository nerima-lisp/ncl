//! The `BIT-` operations on packed, unpacked and mixed bit arrays.

use ncl_arrays::{
    ArrayElementType, ArrayOptions, array_row_major_ref, array_row_major_set, make_array,
};
use ncl_object::{
    FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_specialized_array,
    specialized_array_offset, widetag, with_rooted_slice,
};

const LENGTHS: [usize; 7] = [0, 1, 31, 32, 33, 64, 65];

type Operation = (&'static str, fn(bool, bool) -> bool);

const OPERATIONS: [Operation; 10] = [
    ("BIT-AND", |a, b| a && b),
    ("BIT-ANDC1", |a, b| !a && b),
    ("BIT-ANDC2", |a, b| a && !b),
    ("BIT-EQV", |a, b| a == b),
    ("BIT-IOR", |a, b| a || b),
    ("BIT-NAND", |a, b| !(a && b)),
    ("BIT-NOR", |a, b| !(a || b)),
    ("BIT-ORC1", |a, b| !a || b),
    ("BIT-ORC2", |a, b| a || !b),
    ("BIT-XOR", |a, b| a != b),
];

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_arrays::register_layouts(&runtime)?;
    ncl_lib_arrays::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, args)
}

const fn left(index: usize) -> bool {
    index.is_multiple_of(2)
}

const fn right(index: usize) -> bool {
    index % 4 < 2
}

fn bits(length: usize, bit: impl Fn(usize) -> bool) -> Vec<Word> {
    (0..length)
        .map(|index| Word::fixnum(i64::from(bit(index))))
        .collect()
}

fn packed(ctx: &mut ThreadContext, runtime: &Runtime, bits: &[Word]) -> Result<Word, ObjectError> {
    make_specialized_array(ctx, runtime, ArrayElementType::Bit, bits)
}

/// The same bits in an adjustable vector, which keeps one bit in a word.
fn unpacked(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    bits: &[Word],
) -> Result<Word, ObjectError> {
    let array = make_array(
        ctx,
        runtime,
        &[bits.len()],
        ArrayOptions {
            element_type: ArrayElementType::Bit,
            initial_element: Word::fixnum(0),
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    for (index, bit) in bits.iter().enumerate() {
        array_row_major_set(ctx, array, index, *bit)?;
    }
    Ok(array)
}

fn check(ctx: &ThreadContext, array: Word, expected: &[Word], what: &str) {
    let stored: Result<Vec<Word>, ObjectError> = (0..expected.len())
        .map(|index| array_row_major_ref(ctx, array, index))
        .collect();
    assert_eq!(stored.as_deref(), Ok(expected), "{what}");
}

fn check_spare_bits(ctx: &ThreadContext, array: Word, expected: &[Word]) {
    let first = specialized_array_offset::DATA;
    let slots = first..first + ArrayElementType::Bit.data_words(expected.len());
    assert_eq!(
        ctx.read_object_words(array, widetag::SPECIALIZED_ARRAY, slots),
        ArrayElementType::Bit.encode(expected)
    );
}

#[test]
fn word_operations_match_bit_by_bit_results() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for length in LENGTHS {
        let (left_bits, right_bits) = (bits(length, left), bits(length, right));
        for (name, operation) in OPERATIONS {
            let expected = bits(length, |index| operation(left(index), right(index)));
            let a = packed(&mut ctx, &runtime, &left_bits)?;
            let b = packed(&mut ctx, &runtime, &right_bits)?;
            let loose = unpacked(&mut ctx, &runtime, &right_bits)?;

            let fresh = call(&runtime, &mut ctx, name, &[a, b])?;
            check(&ctx, fresh, &expected, name);
            check_spare_bits(&ctx, fresh, &expected);
            let mixed = call(&runtime, &mut ctx, name, &[a, loose])?;
            check(&ctx, mixed, &expected, name);
            check_spare_bits(&ctx, mixed, &expected);
            check(&ctx, a, &left_bits, name);
            check(&ctx, b, &right_bits, name);

            // The result may be the second operand, or, with T, the first.
            assert_eq!(call(&runtime, &mut ctx, name, &[a, loose, loose])?, loose);
            check(&ctx, loose, &expected, name);
            assert_eq!(call(&runtime, &mut ctx, name, &[a, b, b])?, b);
            check(&ctx, b, &expected, name);
            let b = packed(&mut ctx, &runtime, &right_bits)?;
            assert_eq!(call(&runtime, &mut ctx, name, &[a, b, Word::TRUE])?, a);
            check(&ctx, a, &expected, name);
            check_spare_bits(&ctx, a, &expected);
        }

        let inverted = bits(length, |index| !left(index));
        let source = packed(&mut ctx, &runtime, &left_bits)?;
        let fresh = call(&runtime, &mut ctx, "BIT-NOT", &[source])?;
        check(&ctx, fresh, &inverted, "BIT-NOT");
        check_spare_bits(&ctx, fresh, &inverted);
        assert_eq!(
            call(&runtime, &mut ctx, "BIT-NOT", &[source, Word::TRUE])?,
            source
        );
        check(&ctx, source, &inverted, "BIT-NOT");
    }
    Ok(())
}

#[test]
fn operands_of_other_lengths_and_types_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let long = packed(&mut ctx, &runtime, &bits(33, left))?;
    // Both lengths take two payload words.
    let longer = packed(&mut ctx, &runtime, &bits(34, left))?;
    let string = ncl_object::make_string(&mut ctx, &runtime, &['a'; 33])?;
    for args in [
        [long, longer, Word::NIL],
        [long, long, longer],
        [long, string, Word::NIL],
        [long, long, string],
        [Word::fixnum(1), long, Word::NIL],
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, "BIT-IOR", &args),
            Err(ObjectError::TypeError)
        );
    }
    check(&ctx, longer, &bits(34, left), "unchanged");
    Ok(())
}

#[test]
fn word_operations_survive_gc_stress() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let a = packed(&mut ctx, &runtime, &bits(65, left))?;
    let b = packed(&mut ctx, &runtime, &bits(65, right))?;
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    with_rooted_slice(&mut ctx, &[a, b], |ctx, rooted| {
        for (name, operation) in OPERATIONS {
            let result = call(&runtime, ctx, name, rooted)?;
            let expected = bits(65, |index| operation(left(index), right(index)));
            check(ctx, result, &expected, name);
        }
        Ok(())
    })
}
