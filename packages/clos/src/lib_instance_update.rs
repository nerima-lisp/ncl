//! The standard generic function `UPDATE-INSTANCE-FOR-REDEFINED-CLASS`.

use super::lib_method_combination_registration::{
    adapted_registration, dispatch_standard_generic_function, initialize_generic_function,
};
use super::{
    BuiltinArgs, BuiltinName, BuiltinPackage, COMMON_LISP, LambdaList, MultipleValues, ObjectError,
    Registration, Runtime, Scope, ThreadContext, Word, initialization,
};

const NAME: &str = "UPDATE-INSTANCE-FOR-REDEFINED-CLASS";
const DEFAULT_METHOD: &str = "%UPDATE-INSTANCE-FOR-REDEFINED-CLASS-DEFAULT";

const fn parameter(name: &'static str) -> ncl_object::Parameter {
    ncl_object::Parameter {
        name: BuiltinName::new(name),
        ty: ncl_object::ParameterType::Any,
    }
}

const PARAMETERS: [ncl_object::Parameter; 4] = [
    parameter("INSTANCE"),
    parameter("ADDED-SLOTS"),
    parameter("DISCARDED-SLOTS"),
    parameter("PROPERTY-LIST"),
];
const LAMBDA_LIST: LambdaList = LambdaList::with_rest(&PARAMETERS, parameter("INITARGS"));

pub fn registrations() -> [Registration; 2] {
    [
        adapted_registration(
            BuiltinPackage::CommonLisp,
            NAME,
            LAMBDA_LIST,
            update_instance,
        ),
        adapted_registration(
            BuiltinPackage::NclMop,
            DEFAULT_METHOD,
            LAMBDA_LIST,
            initialization::update_for_redefined_class_builtin,
        ),
    ]
}

/// Attach the first method of the generic function of [`registrations`].
pub fn initialize(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.intern(runtime, COMMON_LISP, NAME)?;
    initialize_generic_function(
        &mut scope,
        runtime,
        name,
        &[
            "%INSTANCE",
            "%ADDED-SLOTS",
            "%DISCARDED-SLOTS",
            "%PROPERTY-LIST",
        ],
        &[("STANDARD-OBJECT", DEFAULT_METHOD)],
    )
}

fn update_instance(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, NAME, args, values)
}
