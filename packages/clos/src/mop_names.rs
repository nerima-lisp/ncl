//! The `NCL-MOP` external names of the metaobject protocol.
//!
//! A name listed here is only a symbol. Calling one that has no definition
//! signals `UNDEFINED-FUNCTION`, and passing a missing class to `FIND-CLASS`
//! signals an error. A class that inherits from a missing class cannot be
//! instantiated.

use super::{NCL_MOP, ObjectError, Package, Runtime, Scope, ThreadContext};

const NAMES: [&str; 83] = [
    "ACCESSOR-METHOD-SLOT-DEFINITION",
    "ADD-DEPENDENT",
    "ADD-DIRECT-METHOD",
    "ADD-DIRECT-SUBCLASS",
    "CLASS-DEFAULT-INITARGS",
    "CLASS-DIRECT-DEFAULT-INITARGS",
    "CLASS-DIRECT-SLOTS",
    "CLASS-DIRECT-SUBCLASSES",
    "CLASS-DIRECT-SUPERCLASSES",
    "CLASS-FINALIZED-P",
    "CLASS-PRECEDENCE-LIST",
    "CLASS-PROTOTYPE",
    "CLASS-SLOTS",
    "COMPUTE-APPLICABLE-METHODS-USING-CLASSES",
    "COMPUTE-CLASS-PRECEDENCE-LIST",
    "COMPUTE-DEFAULT-INITARGS",
    "COMPUTE-DISCRIMINATING-FUNCTION",
    "COMPUTE-EFFECTIVE-METHOD",
    "COMPUTE-EFFECTIVE-SLOT-DEFINITION",
    "COMPUTE-SLOTS",
    "DIRECT-SLOT-DEFINITION",
    "DIRECT-SLOT-DEFINITION-CLASS",
    "EFFECTIVE-SLOT-DEFINITION",
    "EFFECTIVE-SLOT-DEFINITION-CLASS",
    "ENSURE-CLASS",
    "ENSURE-CLASS-USING-CLASS",
    "ENSURE-GENERIC-FUNCTION-USING-CLASS",
    "EQL-SPECIALIZER",
    "EQL-SPECIALIZER-OBJECT",
    "EXTRACT-LAMBDA-LIST",
    "EXTRACT-SPECIALIZER-NAMES",
    "FINALIZE-INHERITANCE",
    "FIND-METHOD-COMBINATION",
    "FORWARD-REFERENCED-CLASS",
    "FUNCALLABLE-STANDARD-CLASS",
    "FUNCALLABLE-STANDARD-INSTANCE-ACCESS",
    "FUNCALLABLE-STANDARD-OBJECT",
    "GENERIC-FUNCTION-ARGUMENT-PRECEDENCE-ORDER",
    "GENERIC-FUNCTION-DECLARATIONS",
    "GENERIC-FUNCTION-LAMBDA-LIST",
    "GENERIC-FUNCTION-METHOD-CLASS",
    "GENERIC-FUNCTION-METHOD-COMBINATION",
    "GENERIC-FUNCTION-METHODS",
    "GENERIC-FUNCTION-NAME",
    "INTERN-EQL-SPECIALIZER",
    "MAKE-METHOD-LAMBDA",
    "MAP-DEPENDENTS",
    "METAOBJECT",
    "METHOD-FUNCTION",
    "METHOD-GENERIC-FUNCTION",
    "METHOD-LAMBDA-LIST",
    "METHOD-SPECIALIZERS",
    "READER-METHOD-CLASS",
    "REMOVE-DEPENDENT",
    "REMOVE-DIRECT-METHOD",
    "REMOVE-DIRECT-SUBCLASS",
    "SET-FUNCALLABLE-INSTANCE-FUNCTION",
    "SLOT-BOUNDP-USING-CLASS",
    "SLOT-DEFINITION",
    "SLOT-DEFINITION-ALLOCATION",
    "SLOT-DEFINITION-INITARGS",
    "SLOT-DEFINITION-INITFORM",
    "SLOT-DEFINITION-INITFUNCTION",
    "SLOT-DEFINITION-LOCATION",
    "SLOT-DEFINITION-NAME",
    "SLOT-DEFINITION-READERS",
    "SLOT-DEFINITION-TYPE",
    "SLOT-DEFINITION-WRITERS",
    "SLOT-MAKUNBOUND-USING-CLASS",
    "SLOT-VALUE-USING-CLASS",
    "SPECIALIZER",
    "SPECIALIZER-DIRECT-GENERIC-FUNCTIONS",
    "SPECIALIZER-DIRECT-METHODS",
    "STANDARD-ACCESSOR-METHOD",
    "STANDARD-DIRECT-SLOT-DEFINITION",
    "STANDARD-EFFECTIVE-SLOT-DEFINITION",
    "STANDARD-INSTANCE-ACCESS",
    "STANDARD-READER-METHOD",
    "STANDARD-SLOT-DEFINITION",
    "STANDARD-WRITER-METHOD",
    "UPDATE-DEPENDENT",
    "VALIDATE-SUPERCLASS",
    "WRITER-METHOD-CLASS",
];

/// Intern and export the metaobject protocol names that `COMMON-LISP` does not
/// export.
///
/// # Errors
/// Returns the first package or allocation error.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for name in NAMES {
        let mut scope = Scope::new(ctx);
        let symbol = scope.intern(runtime, NCL_MOP, name)?;
        let package = runtime.ensure_package(scope.context_mut(), NCL_MOP)?;
        let name = ncl_object::symbol_name(scope.context(), scope.get(symbol).as_word())?;
        ncl_packages::PackageOperations::export(
            Package::from_word(package),
            scope.context_mut(),
            runtime,
            name,
        )?;
    }
    Ok(())
}
