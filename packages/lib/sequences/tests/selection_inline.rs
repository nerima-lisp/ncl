//! Selections that decide elements without a Lisp call give the results of the call.

use ncl_object::{
    ArrayElementType, BuiltinIdentifier, BuiltinName, BuiltinPackage, FunctionObject, ObjectError,
    Package, Runtime, ThreadContext, Word,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PREDICATES: [&str; 5] = ["ZEROP", "PLUSP", "MINUSP", "EVENP", "ODDP"];

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_numbers::register(&runtime, &mut ctx)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn standard(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Result<Word, ObjectError> {
    runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)
}

/// The symbol designates the same function but is always called.
fn symbol(runtime: &Runtime, name: &'static str) -> Result<Word, ObjectError> {
    runtime
        .builtin_symbol(BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new(name),
        ))
        .ok_or(ObjectError::Unbound)
}

fn keyword(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    Ok(symbol)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(standard(runtime, ctx, name)?)?;
    runtime.call_builtin(ctx, function, args)
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, values: &[Word]) -> Result<Word, ObjectError> {
    values.iter().rev().try_fold(Word::NIL, |tail, value| {
        ncl_object::make_cons(ctx, runtime, *value, tail)
    })
}

fn elements(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut values = Vec::new();
    while list != Word::NIL {
        values.push(ncl_object::car(ctx, list)?);
        list = ncl_object::cdr(ctx, list)?;
    }
    Ok(values)
}

/// Sequences of every representation, with and without elements that are not
/// fixnums, and one with an element that is no number.
fn sequences(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<Vec<Word>, ObjectError> {
    let fixnums = [3, -1, 0, 4, -1, 7, 3].map(Word::fixnum);
    let float = ncl_object::make_double(ctx, runtime, 3.0)?.into();
    let big = ncl_object::make_bignum_from_i128(ctx, runtime, 1 << 80)?.into();
    let mixed = [
        Word::fixnum(4),
        float,
        Word::fixnum(3),
        big,
        Word::fixnum(-1),
    ];
    let broken = [Word::fixnum(4), Word::character(97), Word::fixnum(3)];
    Ok(vec![
        Word::NIL,
        list(runtime, ctx, &fixnums)?,
        ncl_object::make_simple_vector(ctx, runtime, &fixnums)?,
        ncl_object::make_specialized_array(ctx, runtime, ArrayElementType::Fixnum, &fixnums)?,
        ncl_object::make_specialized_array(
            ctx,
            runtime,
            ArrayElementType::Unsigned,
            &[Word::fixnum(4), big, Word::fixnum(3)],
        )?,
        list(runtime, ctx, &mixed)?,
        ncl_object::make_simple_vector(ctx, runtime, &mixed)?,
        ncl_object::make_simple_vector(ctx, runtime, &broken)?,
    ])
}

#[test]
fn number_equality_agrees_with_the_called_function() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let test = keyword(&runtime, ctx, "TEST")?;
    let from_end = keyword(&runtime, ctx, "FROM-END")?;
    let inline = standard(&runtime, ctx, "=")?;
    let called = symbol(&runtime, "=")?;
    let float = ncl_object::make_double(ctx, &runtime, 3.0)?.into();
    for sequence in sequences(&runtime, ctx)? {
        for object in [Word::fixnum(3), Word::fixnum(-1), Word::fixnum(9), float] {
            for operation in ["FIND", "POSITION", "COUNT"] {
                for direction in [Word::NIL, Word::TRUE] {
                    let [first, second] = [inline, called].map(|function| {
                        let args = [object, sequence, test, function, from_end, direction];
                        call(&runtime, ctx, operation, &args)
                    });
                    assert_eq!(first, second, "{operation} from-end {direction:?}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn fixnum_predicates_agree_with_the_called_functions() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let from_end = keyword(&runtime, ctx, "FROM-END")?;
    for sequence in sequences(&runtime, ctx)? {
        for predicate in PREDICATES {
            let inline = standard(&runtime, ctx, predicate)?;
            let called = symbol(&runtime, predicate)?;
            for operation in ["FIND-IF", "POSITION-IF-NOT", "COUNT-IF", "COUNT-IF-NOT"] {
                for direction in [Word::NIL, Word::TRUE] {
                    let [first, second] = [inline, called].map(|function| {
                        let args = [function, sequence, from_end, direction];
                        call(&runtime, ctx, operation, &args)
                    });
                    assert_eq!(first, second, "{operation} {predicate} {direction:?}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_range_and_a_count_limit_inline_decisions() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let [test, start, end, count, from_end] =
        ["TEST", "START", "END", "COUNT", "FROM-END"].map(|name| keyword(&runtime, ctx, name));
    let (test, start, end) = (test?, start?, end?);
    let (count, from_end) = (count?, from_end?);
    let equal = standard(&runtime, ctx, "=")?;
    let one = Word::fixnum(1);
    let source = list(&runtime, ctx, &[1, 2, 1, 1, 3, 1].map(Word::fixnum))?;

    let ranged = [one, source, test, equal, start, one, end, Word::fixnum(4)];
    assert_eq!(
        call(&runtime, ctx, "POSITION", &ranged),
        Ok(Word::fixnum(2))
    );
    assert_eq!(call(&runtime, ctx, "COUNT", &ranged), Ok(Word::fixnum(2)));
    let outside = [one, source, test, equal, end, Word::fixnum(7)];
    assert_eq!(
        call(&runtime, ctx, "POSITION", &outside),
        Err(ObjectError::TypeError)
    );

    let two = Word::fixnum(2);
    let last = [one, source, test, equal, count, two, from_end, Word::TRUE];
    let result = call(&runtime, ctx, "REMOVE", &last)?;
    assert_eq!(elements(ctx, result)?, [1, 2, 1, 3].map(Word::fixnum));
    let none = [one, source, test, equal, count, Word::fixnum(0)];
    let result = call(&runtime, ctx, "REMOVE", &none)?;
    assert_eq!(elements(ctx, result)?, [1, 2, 1, 1, 3, 1].map(Word::fixnum));
    Ok(())
}

#[test]
fn a_dotted_list_is_rejected() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let dotted = ncl_object::make_cons(ctx, &runtime, Word::fixnum(1), Word::fixnum(2))?;
    assert_eq!(
        call(&runtime, ctx, "POSITION", &[Word::fixnum(9), dotted]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn duplicates_are_compared_by_key_and_test() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let [key, test, test_not, from_end] =
        ["KEY", "TEST", "TEST-NOT", "FROM-END"].map(|name| keyword(&runtime, ctx, name));
    let (key, test, test_not, from_end) = (key?, test?, test_not?, from_end?);
    let negate = standard(&runtime, ctx, "-")?;
    let equal = standard(&runtime, ctx, "=")?;
    let float = ncl_object::make_double(ctx, &runtime, 1.0)?.into();
    let source = [Word::fixnum(1), Word::fixnum(2), float, Word::fixnum(2)];
    let source = list(&runtime, ctx, &source)?;
    let (one, two) = (Word::fixnum(1), Word::fixnum(2));

    let cases: [(&[Word], &[Word]); 6] = [
        (&[], &[one, float, two]),
        (&[test, equal], &[float, two]),
        (&[test, equal, from_end, Word::TRUE], &[one, two]),
        (&[key, negate], &[one, float, two]),
        (&[key, negate, test, equal], &[float, two]),
        (&[test_not, equal], &[two, two]),
    ];
    for (options, expected) in cases {
        let args = [&[source], options].concat();
        let result = call(&runtime, ctx, "REMOVE-DUPLICATES", &args)?;
        assert_eq!(elements(ctx, result)?, expected);
    }
    Ok(())
}
