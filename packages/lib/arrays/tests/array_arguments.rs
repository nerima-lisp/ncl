//! Keyword parsing, error reporting, and `sbit` subscripts of the array builtins.

use ncl_arrays::{ArrayOptions, array_row_major_ref, make_array};
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, FunctionObject, LispError, ObjectError, ObjectRef, ObjectType, Package,
    ProgramError, Runtime, StorageCondition, ThreadContext, Word, array_offset, car, cdr,
    classify_object, make_cons, make_simple_vector, make_string, pop_root, push_root, put,
    string_ref, symbol_name, with_rooted_slice,
};

const CL: &str = "COMMON-LISP";
const KEYWORD: &str = "KEYWORD";
const ZERO: Word = Word::fixnum(0);
const ONE: Word = Word::fixnum(1);
const TWO: Word = Word::fixnum(2);
const UNKNOWN_KEYWORD: Word = Word::fixnum(101);
const ODD_ARGUMENTS: Word = Word::fixnum(102);
/// Bounds the allocation failure sweep; reporting an error allocates a few times.
const ALLOCATION_LIMIT: usize = 256;

/// Answer a code for a keyword program error, the datum of an `ARRAY` type
/// error, and `(datum . expected-type)` for a complete type error.
fn describe_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    match error {
        LispError::ProgramError(ProgramError::UnknownKeyword) => Ok(UNKNOWN_KEYWORD),
        LispError::ProgramError(ProgramError::OddKeywordArguments) => Ok(ODD_ARGUMENTS),
        LispError::TypeError {
            datum,
            expected: ObjectType::Array,
        } => Ok(datum),
        LispError::Condition(ConditionErrorData::TypeError {
            datum,
            expected_type,
        }) => make_cons(ctx, runtime, datum, expected_type),
        _ => Err(ObjectError::Unsupported),
    }
}

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_arrays::register_layouts(&runtime)?;
    ncl_lib_arrays::register(&runtime, &mut ctx)?;
    runtime.register_lisp_error_converter(describe_error);
    Ok((runtime, ctx))
}

fn intern(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, package)
        .ok_or(ObjectError::PackageConflict)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, CL, name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, args)
}

fn call_setf_sbit(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let accessor = intern(runtime, ctx, CL, "SBIT")?;
    let function = runtime
        .setf_function(ctx, accessor)?
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, args)
}

#[test]
fn sbit_set_rejects_incomplete_arguments_and_damaged_arrays() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let function = runtime
        .function(&mut ctx, "NCL-EXT", "SBIT-SET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let bits = array(&runtime, &mut ctx, &[1], ArrayElementType::Bit, false, None)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[bits]),
        Err(ObjectError::TypeError)
    );
    put(&mut ctx, bits, array_offset::ELEMENT_TYPE, Word::TRUE)?;
    assert!(
        runtime
            .call_builtin(&mut ctx, function, &[bits, ZERO, ONE])
            .is_err()
    );
    Ok(())
}

fn array(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    dimensions: &[usize],
    element_type: ArrayElementType,
    adjustable: bool,
    fill_pointer: Option<usize>,
) -> Result<Word, ObjectError> {
    make_array(
        ctx,
        runtime,
        dimensions,
        ArrayOptions {
            element_type,
            initial_element: ZERO,
            adjustable,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
}

/// The result of a call and the condition it signalled.
type Outcome = (Result<Word, ObjectError>, Option<Word>);

/// The outcomes, with any signalled condition, of making a one-element array
/// and of adjusting an empty one to one element.
fn outcomes(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    options: &[Word],
) -> Result<[Outcome; 2], ObjectError> {
    let made = call(runtime, ctx, "MAKE-ARRAY", &[&[ONE], options].concat());
    let made = (made, ctx.take_pending_condition());
    let empty = array(runtime, ctx, &[0], ArrayElementType::T, true, None)?;
    let arguments = [&[empty, ONE], options].concat();
    let adjusted = call(runtime, ctx, "ADJUST-ARRAY", &arguments);
    Ok([made, (adjusted, ctx.take_pending_condition())])
}

#[test]
fn the_leftmost_of_repeated_keywords_wins() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = intern(&runtime, &mut ctx, KEYWORD, "INITIAL-ELEMENT")?;
    for (result, _) in outcomes(&runtime, &mut ctx, &[element, ONE, element, TWO])? {
        assert_eq!(array_row_major_ref(&ctx, result?, 0)?, ONE);
    }
    Ok(())
}

#[test]
fn a_true_leftmost_allow_other_keys_permits_unknown_keywords() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = intern(&runtime, &mut ctx, KEYWORD, "INITIAL-ELEMENT")?;
    let allow = intern(&runtime, &mut ctx, KEYWORD, "ALLOW-OTHER-KEYS")?;
    let unknown = intern(&runtime, &mut ctx, KEYWORD, "NOT-AN-ARRAY-OPTION")?;
    let plain = intern(&runtime, &mut ctx, CL, "INITIAL-ELEMENT")?;
    let (yes, no) = (Word::TRUE, Word::NIL);
    for options in [
        &[element, ONE, allow, yes][..],
        &[element, ONE, allow, no],
        &[unknown, TWO, element, ONE, allow, yes],
        &[allow, yes, allow, no, unknown, TWO, element, ONE],
        &[plain, TWO, element, ONE, allow, yes],
        &[Word::NIL, TWO, element, ONE, allow, yes],
    ] {
        for (result, _) in outcomes(&runtime, &mut ctx, options)? {
            assert_eq!(array_row_major_ref(&ctx, result?, 0)?, ONE);
        }
    }
    for options in [
        &[unknown, TWO][..],
        &[allow, no, unknown, TWO],
        &[allow, no, allow, yes, unknown, TWO],
        &[plain, ONE],
        &[Word::NIL, ONE],
        &[ONE, TWO],
        &[ONE, TWO, allow, yes],
    ] {
        for outcome in outcomes(&runtime, &mut ctx, options)? {
            assert_eq!(
                outcome,
                (Err(ObjectError::TypeError), Some(UNKNOWN_KEYWORD))
            );
        }
    }
    Ok(())
}

#[test]
fn an_odd_keyword_list_is_a_program_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = intern(&runtime, &mut ctx, KEYWORD, "INITIAL-ELEMENT")?;
    let allow = intern(&runtime, &mut ctx, KEYWORD, "ALLOW-OTHER-KEYS")?;
    for options in [&[element][..], &[allow, Word::TRUE, element]] {
        for outcome in outcomes(&runtime, &mut ctx, options)? {
            assert_eq!(outcome, (Err(ObjectError::TypeError), Some(ODD_ARGUMENTS)));
        }
    }
    Ok(())
}

#[test]
fn nil_options_mean_absent_and_a_bad_offset_is_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let fill_pointer = intern(&runtime, &mut ctx, KEYWORD, "FILL-POINTER")?;
    let displaced_to = intern(&runtime, &mut ctx, KEYWORD, "DISPLACED-TO")?;
    let offset = intern(&runtime, &mut ctx, KEYWORD, "DISPLACED-INDEX-OFFSET")?;
    let absent = [fill_pointer, Word::NIL, displaced_to, Word::NIL];
    for (result, _) in outcomes(&runtime, &mut ctx, &absent)? {
        let result = result?;
        for name in ["ARRAY-HAS-FILL-POINTER-P", "ARRAY-DISPLACEMENT"] {
            assert_eq!(call(&runtime, &mut ctx, name, &[result])?, Word::NIL);
        }
    }
    let target = make_simple_vector(&mut ctx, &runtime, &[ZERO, ONE])?;
    for value in [Word::fixnum(-1), Word::NIL] {
        let options = [displaced_to, target, offset, value];
        for (result, _) in outcomes(&runtime, &mut ctx, &options)? {
            assert_eq!(result, Err(ObjectError::TypeError));
        }
    }
    Ok(())
}

#[test]
fn options_survive_a_collection_while_the_element_type_is_upgraded() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element_type = intern(&runtime, &mut ctx, KEYWORD, "ELEMENT-TYPE")?;
    let element = intern(&runtime, &mut ctx, KEYWORD, "INITIAL-ELEMENT")?;
    let mut specifier = Word::NIL;
    let specifier_token = push_root(&mut ctx, &mut specifier);
    for name in ["CONS", "SYMBOL", "OR"] {
        let symbol = intern(&runtime, &mut ctx, CL, name)?;
        specifier = make_cons(&mut ctx, &runtime, symbol, specifier)?;
    }
    let value = make_cons(&mut ctx, &runtime, Word::fixnum(5), Word::NIL)?;
    let arguments = [ONE, element_type, specifier, element, value];
    with_rooted_slice(&mut ctx, &arguments, |ctx, arguments| {
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        let made = call(&runtime, ctx, "MAKE-ARRAY", arguments)?;
        let stored = array_row_major_ref(ctx, made, 0)?;
        assert_eq!(car(ctx, stored)?, Word::fixnum(5));
        Ok(())
    })?;
    assert!(pop_root(&mut ctx, specifier_token));
    Ok(())
}

#[test]
fn a_non_array_argument_is_the_datum_of_an_array_type_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for datum in [Word::fixnum(7), Word::NIL] {
        for (name, arguments) in [
            ("ADJUSTABLE-ARRAY-P", &[datum][..]),
            ("ARRAY-HAS-FILL-POINTER-P", &[datum]),
            ("ARRAY-RANK", &[datum]),
            ("ARRAY-DIMENSION", &[datum, ZERO]),
            ("ARRAY-DIMENSIONS", &[datum]),
            ("ARRAY-TOTAL-SIZE", &[datum]),
            ("ARRAY-IN-BOUNDS-P", &[datum, ZERO]),
            ("ARRAY-ELEMENT-TYPE", &[datum]),
            ("ARRAY-DISPLACEMENT", &[datum]),
            ("ARRAY-ROW-MAJOR-INDEX", &[datum, ZERO]),
            ("ADJUST-ARRAY", &[datum, ONE]),
            ("SBIT", &[datum, ZERO]),
        ] {
            assert_eq!(
                call(&runtime, &mut ctx, name, arguments),
                Err(ObjectError::TypeError),
                "{name}"
            );
            assert_eq!(ctx.take_pending_condition(), Some(datum), "{name}");
        }
        assert_eq!(
            call_setf_sbit(&runtime, &mut ctx, &[ONE, datum, ZERO]),
            Err(ObjectError::TypeError)
        );
        assert_eq!(ctx.take_pending_condition(), Some(datum));
    }
    let vector = make_simple_vector(&mut ctx, &runtime, &[ZERO])?;
    for name in ["ADJUSTABLE-ARRAY-P", "ARRAY-HAS-FILL-POINTER-P"] {
        assert_eq!(call(&runtime, &mut ctx, name, &[vector])?, Word::NIL);
    }
    Ok(())
}

/// Render a tree of symbols as text.
fn symbol_tree(ctx: &ThreadContext, word: Word) -> Result<String, ObjectError> {
    if word == Word::NIL {
        return Ok("()".to_owned());
    }
    if matches!(classify_object(ctx, word), ObjectRef::Cons(_)) {
        let head = symbol_tree(ctx, car(ctx, word)?)?;
        let tail = symbol_tree(ctx, cdr(ctx, word)?)?;
        return Ok(format!("({head} . {tail})"));
    }
    let name = symbol_name(ctx, word)?;
    (0..ncl_object::string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect()
}

#[test]
fn fill_pointer_reports_the_vector_type_it_requires() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let plain = array(&runtime, &mut ctx, &[2], ArrayElementType::T, false, None)?;
    let text = make_string(&mut ctx, &runtime, &['a'])?;
    let filled = array(
        &runtime,
        &mut ctx,
        &[2],
        ArrayElementType::T,
        false,
        Some(1),
    )?;
    assert_eq!(call(&runtime, &mut ctx, "FILL-POINTER", &[filled])?, ONE);
    for datum in [ONE, Word::NIL, plain, text] {
        assert_eq!(
            call(&runtime, &mut ctx, "FILL-POINTER", &[datum]),
            Err(ObjectError::TypeError)
        );
        let error = ctx.take_pending_condition().ok_or(ObjectError::Layout)?;
        assert_eq!(car(&ctx, error)?, datum);
        assert_eq!(
            symbol_tree(&ctx, cdr(&ctx, error)?)?,
            "(AND . (VECTOR . ((SATISFIES . (ARRAY-HAS-FILL-POINTER-P . ())) . ())))"
        );
    }
    Ok(())
}

#[test]
fn fill_pointer_reports_a_failed_allocation_of_its_type_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for count in 0..ALLOCATION_LIMIT {
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = call(&runtime, &mut ctx, "FILL-POINTER", &[ONE]);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result == Err(ObjectError::TypeError) {
            assert!(count > 0);
            return Ok(());
        }
        assert_eq!(
            result,
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)),
            "allocation {count}"
        );
    }
    panic!("FILL-POINTER never reported its type error");
}

#[test]
fn sbit_reads_and_stores_simple_bit_arrays_of_any_rank() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for (dimensions, subscripts) in [
        (&[][..], &[][..]),
        (&[3], &[TWO]),
        (&[1, 1], &[ZERO, ZERO]),
        (&[3, 2], &[TWO, ONE]),
    ] {
        let bit = ArrayElementType::Bit;
        let bits = array(&runtime, &mut ctx, dimensions, bit, false, None)?;
        let read = [&[bits], subscripts].concat();
        assert_eq!(call(&runtime, &mut ctx, "SBIT", &read)?, ZERO);
        let store = [&[ONE, bits], subscripts].concat();
        assert_eq!(call_setf_sbit(&runtime, &mut ctx, &store)?, ONE);
        assert_eq!(call(&runtime, &mut ctx, "SBIT", &read)?, ONE);
        assert_eq!(call(&runtime, &mut ctx, "BIT", &read)?, ONE);
        let clear = [&[ZERO, bits], subscripts].concat();
        assert_eq!(call_setf_sbit(&runtime, &mut ctx, &clear)?, ZERO);
        assert_eq!(call(&runtime, &mut ctx, "SBIT", &read)?, ZERO);
        let not_a_bit = [&[TWO, bits], subscripts].concat();
        assert_eq!(
            call_setf_sbit(&runtime, &mut ctx, &not_a_bit),
            Err(ObjectError::TypeError)
        );
        assert_eq!(call(&runtime, &mut ctx, "SBIT", &read)?, ZERO);
    }
    Ok(())
}

#[test]
fn sbit_rejects_bad_subscripts_and_arrays_that_are_not_simple() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bit = ArrayElementType::Bit;
    let bits = array(&runtime, &mut ctx, &[2, 2], bit, false, None)?;
    for subscripts in [
        &[][..],
        &[ONE],
        &[ONE, TWO],
        &[Word::fixnum(-1), ZERO],
        &[Word::NIL, ZERO],
        &[ZERO, ZERO, ZERO, ONE],
    ] {
        let read = [&[bits], subscripts].concat();
        assert_eq!(
            call(&runtime, &mut ctx, "SBIT", &read),
            Err(ObjectError::TypeError)
        );
        let store = [&[ONE, bits], subscripts].concat();
        assert_eq!(
            call_setf_sbit(&runtime, &mut ctx, &store),
            Err(ObjectError::TypeError)
        );
    }
    let adjustable = array(&runtime, &mut ctx, &[2, 2], bit, true, None)?;
    let general = ArrayElementType::T;
    let general = array(&runtime, &mut ctx, &[2, 2], general, false, None)?;
    for other in [adjustable, general, ONE] {
        assert_eq!(
            call(&runtime, &mut ctx, "SBIT", &[other, ZERO, ZERO]),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            call_setf_sbit(&runtime, &mut ctx, &[ONE, other, ZERO, ZERO]),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(
        call(&runtime, &mut ctx, "SIMPLE-BIT-VECTOR-P", &[bits])?,
        Word::NIL
    );
    Ok(())
}
