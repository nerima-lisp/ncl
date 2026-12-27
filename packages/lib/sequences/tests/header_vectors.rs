//! Selections read vectors with a header in place of their simple storage.

use ncl_arrays::{ArrayOptions, array_row_major_set, make_array};
use ncl_object::{
    ArrayElementType, FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word,
    make_specialized_array,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const fn options(element_type: ArrayElementType, fill_pointer: Option<usize>) -> ArrayOptions {
    ArrayOptions {
        element_type,
        initial_element: Word::fixnum(0),
        adjustable: true,
        fill_pointer,
        displaced_to: None,
        displaced_index_offset: 0,
    }
}

const fn displaced(element_type: ArrayElementType, target: Word, offset: usize) -> ArrayOptions {
    ArrayOptions {
        displaced_to: Some(target),
        displaced_index_offset: offset,
        ..options(element_type, None)
    }
}

fn search(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    operation: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", operation)
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, args)
}

/// Check that `vector` holds exactly the consecutive integers `first..end`.
fn assert_holds(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    vector: Word,
    [first, end]: [i64; 2],
) -> TestResult {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (from_end, _) = Package::from_word(package).intern(ctx, runtime, "FROM-END")?;
    for number in 0..12 {
        let held = (first..end).contains(&number);
        let expected = if held {
            Word::fixnum(number - first)
        } else {
            Word::NIL
        };
        let number = Word::fixnum(number);
        for direction in [Word::NIL, Word::TRUE] {
            let args = [number, vector, from_end, direction];
            assert_eq!(search(runtime, ctx, "POSITION", &args), Ok(expected));
        }
        assert_eq!(
            search(runtime, ctx, "COUNT", &[number, vector]),
            Ok(Word::fixnum(i64::from(held)))
        );
    }
    Ok(())
}

#[test]
fn elements_come_from_the_part_of_the_storage_the_header_selects() -> TestResult {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    let ctx = &mut context;
    ctx.register(&runtime)?;
    ncl_lib_numbers::register(&runtime, ctx)?;
    ncl_lib_sequences::register(&runtime, ctx)?;
    for element_type in [
        ArrayElementType::T,
        ArrayElementType::Fixnum,
        ArrayElementType::Unsigned,
    ] {
        let whole = make_array(ctx, &runtime, &[10], options(element_type, None))?;
        let filled = make_array(ctx, &runtime, &[10], options(element_type, Some(6)))?;
        for (index, number) in (1..11).map(Word::fixnum).enumerate() {
            array_row_major_set(ctx, whole, index, number)?;
            array_row_major_set(ctx, filled, index, number)?;
        }
        assert_holds(&runtime, ctx, whole, [1, 11])?;
        assert_holds(&runtime, ctx, filled, [1, 7])?;

        let part = make_array(ctx, &runtime, &[5], displaced(element_type, whole, 3))?;
        assert_holds(&runtime, ctx, part, [4, 9])?;
        let nested = make_array(ctx, &runtime, &[2], displaced(element_type, part, 1))?;
        assert_holds(&runtime, ctx, nested, [5, 7])?;
        let empty = make_array(ctx, &runtime, &[0], options(element_type, None))?;
        assert_holds(&runtime, ctx, empty, [0, 0])?;
    }
    Ok(())
}

#[test]
fn a_header_over_a_specialized_array_selects_its_part() -> TestResult {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    let ctx = &mut context;
    ctx.register(&runtime)?;
    ncl_lib_numbers::register(&runtime, ctx)?;
    ncl_lib_sequences::register(&runtime, ctx)?;
    let numbers = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(Word::fixnum);
    for element_type in [
        ArrayElementType::Fixnum,
        ArrayElementType::Signed,
        ArrayElementType::Unsigned,
    ] {
        let storage = make_specialized_array(ctx, &runtime, element_type, &numbers)?;
        assert_holds(&runtime, ctx, storage, [1, 11])?;
        let part = make_array(ctx, &runtime, &[5], displaced(element_type, storage, 3))?;
        assert_holds(&runtime, ctx, part, [4, 9])?;
    }
    Ok(())
}
