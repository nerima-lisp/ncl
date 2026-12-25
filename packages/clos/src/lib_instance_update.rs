//! The standard generic function `UPDATE-INSTANCE-FOR-REDEFINED-CLASS`.

use super::lib_method_combination_registration::{
    adapted_registration, dispatch_standard_generic_function, initialize_generic_function,
};
use super::{
    BuiltinArgs, BuiltinFunctionCaller, BuiltinName, BuiltinPackage, COMMON_LISP, LambdaList,
    Local, MultipleValues, ObjectError, Registration, Runtime, Scope, ThreadContext, Word,
    symbol_function,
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
            initialize_added_slots,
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

/// CLHS UPDATE-INSTANCE-FOR-REDEFINED-CLASS: the method on STANDARD-OBJECT calls
/// SHARED-INITIALIZE with the instance, the added slots and the initargs.
fn initialize_added_slots(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let initargs = args
        .as_slice()
        .get(PARAMETERS.len()..)
        .ok_or(ObjectError::TypeError)?;
    let mut words = vec![
        Local::from_word(args.required(0)?),
        Local::from_word(args.required(1)?),
    ];
    words.extend(initargs.iter().copied().map(Local::from_word));
    let mut scope = Scope::new(ctx);
    let arguments = scope.root_many(&words);
    let function = scope.intern(runtime, COMMON_LISP, "SHARED-INITIALIZE")?;
    let function = symbol_function(scope.context(), scope.get(function).as_word())?;
    let function = scope.root(Local::from_word(function));
    let result = scope.call_function(
        runtime,
        function,
        &arguments,
        &mut BuiltinFunctionCaller,
        values,
    )?;
    Ok(scope.get(result).as_word())
}
