//! The function objects `FDEFINITION` and `SYMBOL-FUNCTION` return for special operators.
//!
//! CLHS `FDEFINITION` requires no error for an fbound special operator. CLHS
//! `FUNCALL` requires `UNDEFINED-FUNCTION` for a symbol naming one, and calling
//! its function object signals the same condition.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, CellError, LambdaList, LispError, MultipleValues, ObjectError, Package,
    Parameter, ParameterType, Runtime, RustBuiltin, ThreadContext, Word,
};

fn undefined(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let common = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let (name, _) = Package::from_word(common).intern(ctx, runtime, name)?;
    ctx.set_pending_lisp_error(LispError::CellError(CellError::UndefinedFunction { name }));
    Err(ObjectError::UndefinedFunction)
}

macro_rules! special_operators {
    ($($name:literal)*) => {
        const SPECIAL_OPERATORS: &[(&str, RustBuiltin)] = &[$((
            $name,
            {
                fn call(
                    ctx: &mut ThreadContext,
                    runtime: &Runtime,
                    _: &BuiltinArgs<'_>,
                    _: &mut MultipleValues,
                ) -> Result<Word, ObjectError> {
                    undefined(ctx, runtime, $name)
                }
                call
            },
        )),*];
    };
}

special_operators!(
    "BLOCK" "CATCH" "EVAL-WHEN" "FLET" "FUNCTION" "GO" "IF" "LABELS" "LET" "LET*"
    "LOAD-TIME-VALUE" "LOCALLY" "MACROLET" "MULTIPLE-VALUE-CALL" "MULTIPLE-VALUE-PROG1" "PROGN"
    "PROGV" "QUOTE" "RETURN-FROM" "SETQ" "SYMBOL-MACROLET" "TAGBODY" "THE" "THROW"
    "UNWIND-PROTECT"
);

/// One builtin per operator, so that a saved image restores each by its name.
pub(super) fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let arguments = Parameter {
        name: BuiltinName::new("ARGUMENTS"),
        ty: ParameterType::Any,
    };
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(&[], arguments),
        convention: BuiltinConvention::Adapted,
    };
    for (name, function) in SPECIAL_OPERATORS {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, *function),
        )?;
    }
    Ok(())
}
