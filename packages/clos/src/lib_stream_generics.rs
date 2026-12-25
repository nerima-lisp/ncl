//! `COMMON-LISP` functions of other crates that accept user-defined methods:
//! the stream functions, `DOCUMENTATION` and `PRINT-OBJECT`.

use super::lib_method_combination_registration::{
    DefaultedGenericFunction, dispatch_standard_generic_function,
    initialize_defaulted_generic_function,
};
use super::lib_standard_generics::register_setf_documentation;
use super::{
    BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName, BuiltinPackage,
    COMMON_LISP, FunctionObject, MultipleValues, ObjectError, Runtime, Scope, ThreadContext, Word,
    symbol_function,
};

struct AdoptedGenericFunction {
    generic: DefaultedGenericFunction,
    dispatch: ncl_object::RustBuiltin,
}

macro_rules! adopted_generic_functions {
    ($($dispatch:ident => $name:literal, $default_method:literal, $parameters:expr);+ $(;)?) => {
        $(
            fn $dispatch(
                ctx: &mut ThreadContext,
                runtime: &Runtime,
                args: &BuiltinArgs<'_>,
                values: &mut MultipleValues,
            ) -> Result<Word, ObjectError> {
                dispatch_standard_generic_function(ctx, runtime, $name, args, values)
            }
        )+

        const ADOPTED_GENERIC_FUNCTIONS: &[AdoptedGenericFunction] = &[
            $(AdoptedGenericFunction {
                generic: DefaultedGenericFunction {
                    name: $name,
                    default_method: $default_method,
                    parameters: $parameters,
                },
                dispatch: $dispatch,
            }),+
        ];
    };
}

adopted_generic_functions! {
    close => "CLOSE", "%CLOSE-DEFAULT", &["%STREAM"];
    open_stream_p => "OPEN-STREAM-P", "%OPEN-STREAM-P-DEFAULT", &["%STREAM"];
    stream_element_type => "STREAM-ELEMENT-TYPE", "%STREAM-ELEMENT-TYPE-DEFAULT", &["%STREAM"];
    input_stream_p => "INPUT-STREAM-P", "%INPUT-STREAM-P-DEFAULT", &["%STREAM"];
    output_stream_p => "OUTPUT-STREAM-P", "%OUTPUT-STREAM-P-DEFAULT", &["%STREAM"];
    documentation => "DOCUMENTATION", "%DOCUMENTATION-DEFAULT",
        &["%DOCUMENTED-OBJECT", "%DOCUMENTATION-TYPE"];
    print_object => "PRINT-OBJECT", "%PRINT-OBJECT-DEFAULT", &["%PRINTED-OBJECT", "%STREAM"];
}

/// Turn the registered stream functions, `DOCUMENTATION`, its writer and
/// `PRINT-OBJECT` into generic functions.
///
/// The implementation that is registered when this runs becomes the method on
/// `T`, so the builtins are registered first.
///
/// # Errors
///
/// Returns an error when one of the functions is not registered, or the first
/// allocation or registration error.
pub fn register_stream_generic_functions(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    for function in ADOPTED_GENERIC_FUNCTIONS {
        let generic = function.generic;
        let implementation = registered_implementation(ctx, runtime, generic.name)?;
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::NclMop,
                BuiltinName::new(generic.default_method),
            ),
            implementation,
        )?;
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(generic.name)),
            BuiltinImplementation {
                function: function.dispatch,
                ..implementation
            },
        )?;
        initialize_defaulted_generic_function(ctx, runtime, generic)?;
    }
    register_setf_documentation(ctx, runtime)
}

fn registered_implementation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<BuiltinImplementation, ObjectError> {
    let mut scope = Scope::new(ctx);
    let symbol = scope.intern(runtime, COMMON_LISP, name)?;
    let function = symbol_function(scope.context(), scope.get(symbol).as_word())?;
    runtime
        .builtin_implementation(scope.context(), FunctionObject::try_from(function)?)
        .ok_or(ObjectError::UndefinedFunction)
}
