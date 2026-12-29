//! CLOS class descriptors and the NCL-MOP registration boundary.

// `initialization.rs` is also compiled on its own by its integration test.
extern crate self as ncl_clos;

/// Typed CLOS domain aggregates and dispatch metadata.
pub mod domain;
pub mod initialization;
pub mod mop;

use ncl_lib_streams::Stream;
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinFunctionCaller, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, Fixnum, FunctionObject, Handle, Instance, LambdaList, Local,
    MultipleValues, ObjectError, ObjectRef, ObjectType, Package, Runtime, Scope, ThreadContext,
    Word, car, cdr, classify_object, instance_class, make_instance as allocate_instance,
    simple_vector_length, simple_vector_ref, slot_ref, slot_set, symbol_function,
};
use ncl_types::lambda_body::{LambdaBodyElement, split_lambda_body_prefix};

const COMMON_LISP: &str = "COMMON-LISP";
const NCL_MOP: &str = "NCL-MOP";
const CLASS_NAME: usize = 0;
const CLASS_DIRECT_SUPERCLASS: usize = 1;
const CLASS_SLOTS: usize = 2;
const CLASS_KIND: usize = 3;
const CLASS_EFFECTIVE_SLOTS: usize = 4;
/// `CLASS-NAME`; field `CLASS_NAME` keeps the name the class was defined with.
const CLASS_PROPER_NAME: usize = 5;
/// Fixnum naming the registry entry that identifies this vector as a class.
const CLASS_IDENTITY: usize = 6;
/// List of `(initarg . initfunction)` from `:DEFAULT-INITARGS`.
const CLASS_DEFAULT_INITARGS: usize = 7;
const METHOD_REGISTRY_KEY_NAME: &str = "%CLOS-METHODS";
const METHOD_COMBINATION_KEY_NAME: &str = "%CLOS-METHOD-COMBINATION";
const DEFGENERIC_PLIST_NAMES: [(&str, &str); 5] = [
    (COMMON_LISP, "SETF"),
    (COMMON_LISP, "GET"),
    ("NCL", METHOD_COMBINATION_KEY_NAME),
    ("NCL", GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME),
    ("NCL", ARGUMENT_PRECEDENCE_KEY_NAME),
];
const METHOD_COMBINATION_DEFINITION_KEY_NAME: &str = "%CLOS-METHOD-COMBINATION-DEFINITION";
const METHOD_COMBINATION_FUNCTION_KEY_NAME: &str = "%CLOS-METHOD-COMBINATION-FUNCTION";
const SHORT_METHOD_COMBINATION_KEY_NAME: &str = "%CLOS-SHORT-METHOD-COMBINATION";
const SETF_GENERIC_PROXY_KEY_NAME: &str = "%CLOS-SETF-GENERIC-PROXY";

const ARGUMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ARG"),
    ty: ncl_object::ParameterType::Any,
};
const ARGS_1: &[ncl_object::Parameter] = &[ARGUMENT];
const ARGS_2: &[ncl_object::Parameter] = &[ARGUMENT, ARGUMENT];
const ARGS_3: &[ncl_object::Parameter] = &[ARGUMENT, ARGUMENT, ARGUMENT];
const ARGS_4: &[ncl_object::Parameter] = &[ARGUMENT, ARGUMENT, ARGUMENT, ARGUMENT];

include!("lib_helpers.rs");
mod lib_dispatch_custom;
mod lib_dispatch_custom_arguments;
mod lib_dispatch_custom_cache;
mod lib_dispatch_custom_groups;
mod lib_dispatch_effective_methods;
mod lib_dispatch_selection;
mod lib_instance_update;
mod lib_method_combination_eval;
mod lib_method_combination_macro;
mod lib_method_combination_registration;
mod lib_standard_generics;
mod lib_stream_generics;
mod mop_names;
use lib_method_combination_registration::{
    generic_method_registrations, initialize_defaulted_generic_functions,
    register_method_combination_packages,
};
pub use lib_stream_generics::register_stream_generic_functions;
include!("lib_dispatch.rs");
include!("lib_generic_registration.rs");
include!("lib_argument_precedence.rs");
include!("lib_find_method.rs");
include!("lib_lambda_list.rs");
include!("lib_dispatch_cache.rs");
include!("lib_class_memo.rs");
include!("lib_method_protocol.rs");
include!("lib_keyword_arguments.rs");
include!("lib_object_protocol.rs");
include!("lib_next_method_functions.rs");
include!("lib_next_method_check.rs");
include!("lib_macros.rs");
include!("lib_defclass_macro.rs");
include!("lib_defmethod_macro.rs");
include!("lib_defmethod_specializers.rs");
include!("lib_setf_generic_names.rs");
include!("lib_defstruct.rs");
include!("lib_structures.rs");
include!("lib_class_metaclass.rs");
include!("lib_core.rs");
include!("lib_slot_access.rs");
include!("lib_core_typep.rs");
include!("lib_class_table.rs");
include!("lib_class_naming.rs");
include!("lib_class_redefinition.rs");
include!("lib_unfinalized_class.rs");
include!("lib_registration.rs");

/// Bind `*PACKAGE*`, which DEFSTRUCT reads, in a runtime without a loader.
#[cfg(test)]
fn make_current_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<(), ObjectError> {
    let package = runtime
        .find_package(ctx, name)
        .ok_or(ObjectError::TypeError)?;
    let mut scope = Scope::new(ctx);
    let symbol = scope.intern(runtime, COMMON_LISP, "*PACKAGE*")?;
    let symbol = scope.get(symbol).as_word();
    ncl_object::set_symbol_value(scope.context_mut(), symbol, package)
}

#[cfg(test)]
#[path = "tests/defclass_generic_tests.rs"]
mod defclass_generic_tests;

#[cfg(test)]
#[path = "tests/coverage_boundary_tests.rs"]
mod coverage_boundary_tests;

#[cfg(test)]
#[path = "tests/initialization_slots_tests.rs"]
mod initialization_slots_tests;

#[cfg(test)]
#[path = "tests/defmethod_macro_tests.rs"]
mod defmethod_macro_tests;

#[cfg(test)]
#[path = "symbol_plist_tests.rs"]
mod symbol_plist_tests;

#[cfg(test)]
#[path = "tests/generic_missing_arguments.rs"]
mod generic_missing_arguments;
