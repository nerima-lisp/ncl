//! Tests for result type specifiers and for rank-one arrays of every kind.

use ncl_arrays::ArrayOptions;
use ncl_object::{
    ArrayElementType, FunctionObject, LispError, ObjectError, Runtime, ThreadContext, Word,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime)?;
    Ok((runtime, ctx))
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let args = roots.iter().map(|root| root.get()).collect::<Vec<_>>();
        runtime.call_builtin_from_generated_code(ctx, function, &args)
    })
}

enum Form {
    Name(&'static str),
    Integer(i64),
    List(&'static [Self]),
}

fn build(ctx: &mut ThreadContext, runtime: &Runtime, form: &Form) -> Result<Word, ObjectError> {
    match form {
        Form::Name("NIL") => Ok(Word::NIL),
        Form::Name(name) => {
            let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
            Ok(ncl_object::Package::from_word(package)
                .intern(ctx, runtime, name)?
                .0)
        }
        Form::Integer(value) => Ok(Word::fixnum(*value)),
        Form::List(items) => {
            let list = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
            for item in items.iter().rev() {
                let item = build(ctx, runtime, item)?;
                list.set(ncl_object::make_cons(ctx, runtime, item, list.get())?);
            }
            Ok(list.get())
        }
    }
}

fn concatenate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    result_type: &Form,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let source = ncl_object::make_simple_vector(ctx, runtime, values)?;
    let source = ncl_object::HeapRootedWord::new(ctx, source)?;
    let result_type = build(ctx, runtime, result_type)?;
    call(ctx, runtime, "CONCATENATE", &[result_type, source.get()])
}

fn vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    initial_element: Word,
    fill_pointer: Option<usize>,
) -> Result<Word, ObjectError> {
    ncl_arrays::make_array(
        ctx,
        runtime,
        &[4],
        ArrayOptions {
            element_type,
            initial_element,
            adjustable: true,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
}

#[test]
fn element_types_select_the_result_representation() -> Result<(), ObjectError> {
    use Form::{Integer, List, Name};
    let (runtime, mut ctx) = setup()?;
    let cases = [
        (List(&[Name("VECTOR"), Name("BIT")]), ArrayElementType::Bit),
        (
            List(&[Name("VECTOR"), List(&[Name("MOD"), Integer(2)])]),
            ArrayElementType::Bit,
        ),
        (
            List(&[Name("VECTOR"), List(&[Name("MOD"), Integer(9)])]),
            ArrayElementType::Unsigned,
        ),
        (
            List(&[Name("VECTOR"), List(&[Name("INTEGER"), Integer(0)])]),
            ArrayElementType::Unsigned,
        ),
        (
            List(&[Name("VECTOR"), List(&[Name("INTEGER"), Integer(-1)])]),
            ArrayElementType::Signed,
        ),
        (
            List(&[Name("VECTOR"), Name("FIXNUM")]),
            ArrayElementType::Fixnum,
        ),
        (
            List(&[Name("VECTOR"), Name("SINGLE-FLOAT")]),
            ArrayElementType::SingleFloat,
        ),
        (
            List(&[Name("ARRAY"), Name("DOUBLE-FLOAT"), Integer(1)]),
            ArrayElementType::DoubleFloat,
        ),
    ];
    for (result_type, expected) in cases {
        let result = concatenate(&mut ctx, &runtime, &result_type, &[])?;
        assert_eq!(ncl_arrays::array_element_type(&ctx, result)?, expected);
    }
    for result_type in [
        List(&[Name("VECTOR"), Name("NIL")]),
        List(&[Name("VECTOR"), Name("*")]),
        List(&[Name("VECTOR"), Name("SYMBOL")]),
        List(&[Name("VECTOR"), List(&[Name("OR"), Name("SYMBOL")])]),
        List(&[Name("SIMPLE-ARRAY"), Name("*"), List(&[Name("*")])]),
    ] {
        let result = concatenate(&mut ctx, &runtime, &result_type, &[Word::fixnum(5)])?;
        assert_eq!(
            ncl_object::simple_vector_ref(&ctx, result, 0)?,
            Word::fixnum(5)
        );
    }
    Ok(())
}

#[test]
fn unusable_result_types_signal_type_errors() -> Result<(), ObjectError> {
    use Form::{Integer, List, Name};
    let (runtime, mut ctx) = setup()?;
    for result_type in [
        Integer(1),
        Name("SEQUENCE"),
        List(&[Integer(1)]),
        List(&[Name("VECTOR"), Name("NO-SUCH-TYPE")]),
        List(&[Name("VECTOR"), Integer(1)]),
        List(&[Name("VECTOR"), Name("*"), Name("NO-SIZE")]),
        List(&[Name("STRING"), Integer(-1)]),
        List(&[Name("STRING"), Integer(1), Integer(1)]),
        List(&[Name("ARRAY"), Name("*"), Name("*")]),
        List(&[Name("ARRAY"), Name("*"), List(&[Integer(1), Integer(1)])]),
        List(&[Name("SIMPLE-VECTOR"), Integer(2)]),
        Name("NULL"),
    ] {
        assert_eq!(
            concatenate(&mut ctx, &runtime, &result_type, &[Word::fixnum(5)]),
            Err(ObjectError::TypeError)
        );
        assert!(matches!(
            ctx.take_pending_lisp_error(),
            Some(LispError::Condition(_))
        ));
    }
    assert_eq!(
        concatenate(&mut ctx, &runtime, &Name("CONS"), &[]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn adjustable_vectors_keep_their_element_type() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let text = vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Character,
        Word::character(u32::from('a')),
        Some(2),
    )?;
    let copy = call(&mut ctx, &runtime, "COPY-SEQ", &[text])?;
    assert_eq!(ncl_object::string_length(&ctx, copy)?, 2);

    let numbers = vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Fixnum,
        Word::fixnum(3),
        None,
    )?;
    let numbers = ncl_object::HeapRootedWord::new(&ctx, numbers)?;
    assert_eq!(
        call(&mut ctx, &runtime, "LENGTH", &[numbers.get()])?,
        Word::fixnum(4)
    );
    let rest = call(&mut ctx, &runtime, "REMOVE-DUPLICATES", &[numbers.get()])?;
    assert_eq!(
        ncl_arrays::array_element_type(&ctx, rest)?,
        ArrayElementType::Fixnum
    );
    assert_eq!(ncl_object::array_dimensions(&ctx, rest)?, [1]);
    Ok(())
}
