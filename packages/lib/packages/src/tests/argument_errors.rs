use super::super::*;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    FunctionObject, LispError, ObjectError, ObjectType, PackageError, ProgramError, make_string,
};

thread_local! {
    static RECORDED: std::cell::Cell<Option<LispError>> = const { std::cell::Cell::new(None) };
}

/// Stand in for the condition layer and keep the typed error the builtin raised.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature is fixed by LispErrorConverter"
)]
fn record(_: &mut ThreadContext, _: &Runtime, error: LispError) -> Result<Word, ObjectError> {
    RECORDED.set(Some(error));
    Ok(Word::NIL)
}

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    runtime.register_lisp_error_converter(record);
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn common_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn recorded_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Option<LispError>, ObjectError> {
    let function = FunctionObject::try_from(
        runtime
            .function(ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::Layout)?,
    )?;
    RECORDED.set(None);
    assert_eq!(
        runtime.call_builtin(ctx, function, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    Ok(RECORDED.take())
}

const fn type_error(datum: Word, expected: ObjectType) -> LispError {
    LispError::TypeError { datum, expected }
}

#[test]
fn symbol_operators_report_the_rejected_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let datum = Word::fixnum(7);
    for (name, args) in [
        ("BOUNDP", vec![datum]),
        ("FBOUNDP", vec![datum]),
        ("MAKUNBOUND", vec![datum]),
        ("FMAKUNBOUND", vec![datum]),
        ("SET", vec![datum, Word::NIL]),
        ("SPECIAL-OPERATOR-P", vec![datum]),
        ("SYMBOL-FUNCTION", vec![datum]),
        ("SYMBOL-NAME", vec![datum]),
        ("SYMBOL-PACKAGE", vec![datum]),
        ("SYMBOL-PLIST", vec![datum]),
        ("SYMBOL-VALUE", vec![datum]),
        ("COPY-SYMBOL", vec![datum]),
        ("GET", vec![datum, Word::NIL]),
        ("REMPROP", vec![datum, Word::NIL]),
    ] {
        assert_eq!(
            recorded_error(&mut ctx, &runtime, name, &args)?,
            Some(type_error(datum, ObjectType::Symbol)),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn string_arguments_report_the_rejected_value() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let datum = Word::fixnum(-1);
    for (name, args) in [
        ("MAKE-SYMBOL", vec![datum]),
        ("MAKE-SYMBOL", vec![Word::character(u32::from('a'))]),
        ("GENSYM", vec![datum]),
        ("GENSYM", vec![Word::NIL]),
        ("GENTEMP", vec![datum]),
        ("FIND-SYMBOL", vec![datum]),
        ("INTERN", vec![datum]),
        ("FIND-PACKAGE", vec![datum]),
        ("PACKAGE-NAME", vec![datum]),
        ("MAKE-PACKAGE", vec![datum]),
    ] {
        assert_eq!(
            recorded_error(&mut ctx, &runtime, name, &args)?,
            Some(type_error(args[0], ObjectType::String)),
            "{name} {args:?}"
        );
    }
    Ok(())
}

#[test]
fn symbol_list_operators_report_the_rejected_element() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let datum = Word::fixnum(7);
    let symbols = ncl_object::make_cons(&mut ctx, &runtime, datum, Word::NIL)?;
    for name in ["EXPORT", "UNEXPORT", "IMPORT", "SHADOWING-IMPORT"] {
        assert_eq!(
            recorded_error(&mut ctx, &runtime, name, &[symbols])?,
            Some(type_error(datum, ObjectType::Symbol)),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn a_missing_package_is_a_package_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let missing = string(&mut ctx, &runtime, "NO-SUCH-PACKAGE")?;
    assert_eq!(
        recorded_error(&mut ctx, &runtime, "PACKAGE-NAME", &[missing])?,
        Some(LispError::PackageError(PackageError::NotFound))
    );
    Ok(())
}

#[test]
fn invalid_make_package_options_are_classified() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = string(&mut ctx, &runtime, "ARGUMENT-ERRORS")?;
    let unknown = string(&mut ctx, &runtime, "BOGUS")?;
    let documentation = string(&mut ctx, &runtime, "DOCUMENTATION")?;
    let value = Word::fixnum(3);
    assert_eq!(
        recorded_error(&mut ctx, &runtime, "MAKE-PACKAGE", &[name, unknown])?,
        Some(LispError::ProgramError(ProgramError::OddKeywordArguments))
    );
    assert_eq!(
        recorded_error(&mut ctx, &runtime, "MAKE-PACKAGE", &[name, unknown, value])?,
        Some(LispError::ProgramError(ProgramError::UnknownKeyword))
    );
    // A keyword that names no string at all is rejected before it is read as one.
    assert_eq!(
        recorded_error(&mut ctx, &runtime, "MAKE-PACKAGE", &[name, value, value])?,
        Some(LispError::ProgramError(ProgramError::UnknownKeyword))
    );
    assert_eq!(
        recorded_error(
            &mut ctx,
            &runtime,
            "MAKE-PACKAGE",
            &[name, documentation, value]
        )?,
        Some(type_error(value, ObjectType::String))
    );
    Ok(())
}

#[test]
fn a_corrupt_gensym_counter_is_reported() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let common = Package::from_word(
        runtime
            .find_package(&ctx, "COMMON-LISP")
            .ok_or(ObjectError::Layout)?,
    );
    let (counter, _) = common.intern(&mut ctx, &runtime, "*GENSYM-COUNTER*")?;
    let negative_bignum: Word =
        ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, true, &[0, 1])?.into();
    let expected_type = common_symbol(&mut ctx, &runtime, "UNSIGNED-BYTE")?;
    for value in [Word::fixnum(-1), Word::NIL, negative_bignum] {
        ncl_object::set_symbol_value(&mut ctx, counter, value)?;
        assert_eq!(
            recorded_error(&mut ctx, &runtime, "GENSYM", &[])?,
            Some(LispError::Condition(ConditionErrorData::TypeError {
                datum: value,
                expected_type
            }))
        );
    }
    Ok(())
}

#[test]
fn a_corrupt_gensym_counter_reports_a_failed_allocation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let counter = common_symbol(&mut ctx, &runtime, "*GENSYM-COUNTER*")?;
    ncl_object::set_symbol_value(&mut ctx, counter, Word::fixnum(-1))?;
    let gensym = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "GENSYM")
            .ok_or(ObjectError::Layout)?,
    )?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let result = runtime.call_builtin(&mut ctx, gensym, &[]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    Ok(())
}

#[test]
fn package_operators_reject_bad_arguments() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let datum = Word::fixnum(7);
    let name = string(&mut ctx, &runtime, "BAD-ARGUMENTS")?;
    let missing = string(&mut ctx, &runtime, "NO-SUCH-PACKAGE")?;
    let nicknames = string(&mut ctx, &runtime, "NICKNAMES")?;
    let using = string(&mut ctx, &runtime, "USE")?;
    let bad_list = ncl_object::make_cons(&mut ctx, &runtime, datum, Word::NIL)?;
    let missing_list = ncl_object::make_cons(&mut ctx, &runtime, missing, Word::NIL)?;
    let symbol = common_symbol(&mut ctx, &runtime, "CAR")?;
    for (operator, args) in [
        ("MAKE-PACKAGE", vec![name, datum, datum]),
        ("MAKE-PACKAGE", vec![name, nicknames, datum]),
        ("MAKE-PACKAGE", vec![name, nicknames, bad_list]),
        ("MAKE-PACKAGE", vec![name, using, datum]),
        ("MAKE-PACKAGE", vec![name, using, bad_list]),
        ("MAKE-PACKAGE", vec![name, using, missing_list]),
        ("DELETE-PACKAGE", vec![datum]),
        ("DELETE-PACKAGE", vec![missing]),
        ("RENAME-PACKAGE", vec![datum, name]),
        ("RENAME-PACKAGE", vec![missing, name]),
        ("RENAME-PACKAGE", vec![symbol, datum]),
        ("EXPORT", vec![symbol, datum]),
        ("EXPORT", vec![symbol, missing]),
        ("UNEXPORT", vec![symbol, datum]),
        ("IMPORT", vec![symbol, datum]),
        ("SHADOW", vec![bad_list]),
        ("SHADOW", vec![symbol, datum]),
        ("SHADOWING-IMPORT", vec![symbol, datum]),
        ("USE-PACKAGE", vec![datum]),
        ("USE-PACKAGE", vec![missing]),
        ("UNUSE-PACKAGE", vec![datum]),
        ("UNUSE-PACKAGE", vec![missing]),
    ] {
        let function = FunctionObject::try_from(
            runtime
                .function(&mut ctx, "COMMON-LISP", operator)
                .ok_or(ObjectError::Layout)?,
        )?;
        let result = runtime.call_builtin(&mut ctx, function, &args);
        assert!(result.is_err(), "{operator} {args:?} returned {result:?}");
    }
    Ok(())
}

#[test]
fn symbol_function_of_an_unbound_symbol_is_an_undefined_function() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let symbol = common_symbol(&mut ctx, &runtime, "NO-SUCH-FUNCTION")?;
    let function = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "SYMBOL-FUNCTION")
            .ok_or(ObjectError::Layout)?,
    )?;
    RECORDED.set(None);
    assert_eq!(
        runtime.call_builtin(&mut ctx, function, &[symbol]),
        Err(ObjectError::UndefinedFunction)
    );
    assert_eq!(
        RECORDED.take(),
        Some(LispError::CellError(
            ncl_object::CellError::UndefinedFunction { name: symbol }
        ))
    );
    Ok(())
}

#[test]
fn symbol_list_operators_accept_a_lone_designator() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let package_name = string(&mut ctx, &runtime, "LONE-DESIGNATOR")?;
    let name = string(&mut ctx, &runtime, "SHADOWED")?;
    let package = runtime.ensure_package(&mut ctx, "LONE-DESIGNATOR")?;
    let symbol = Package::from_word(package)
        .intern(&mut ctx, &runtime, "ALONE")?
        .0;
    for (operator, designator) in [
        ("EXPORT", symbol),
        ("UNEXPORT", symbol),
        ("IMPORT", symbol),
        ("SHADOWING-IMPORT", symbol),
        ("SHADOW", name),
        ("EXPORT", Word::NIL),
    ] {
        let function = FunctionObject::try_from(
            runtime
                .function(&mut ctx, "COMMON-LISP", operator)
                .ok_or(ObjectError::Layout)?,
        )?;
        assert_eq!(
            runtime.call_builtin(&mut ctx, function, &[designator, package_name]),
            Ok(Word::TRUE),
            "{operator}"
        );
    }
    Ok(())
}
