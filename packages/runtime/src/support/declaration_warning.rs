//! The warning about a declaration that starts with an unrecognized symbol.

use ncl_compiler_front::{FrontError, SymbolRef};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Runtime as ObjectRuntime, ThreadContext, Word,
    make_string,
};
use ncl_types::declaration_names::{is_declaration_name, names_type};

use super::EntryCodeLookup;
use super::macro_caller::{call_builtin_natively, call_failure, expansion_boundary};
use crate::macro_error::expansion;

/// Warn when `name` identifies neither a type nor a proclaimed declaration.
pub fn check(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    name: Word,
    entry_codes: &dyn EntryCodeLookup,
) -> Result<(), FrontError> {
    let name = HeapRootedWord::new(ctx, name)?;
    if names_type(ctx, runtime, name.get())? || is_declaration_name(ctx, runtime, name.get())? {
        return Ok(());
    }
    let declare = SymbolRef::interned("COMMON-LISP", "DECLARE");
    expansion_boundary(
        ctx,
        |ctx| {
            warn(ctx, runtime, &name, entry_codes)
                .map_err(|error| call_failure(ctx, &declare, error))
        },
        &FrontError::Object(ObjectError::NonLocalExit),
        || expansion(&declare, &ObjectError::ControlError.to_string()),
    )
}

fn warn(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    name: &HeapRootedWord,
    entry_codes: &dyn EntryCodeLookup,
) -> Result<(), ObjectError> {
    let message = "unrecognized declaration ~S".chars().collect::<Vec<_>>();
    let message = make_string(ctx, runtime, &message)?;
    let message = HeapRootedWord::new(ctx, message)?;
    let warn = runtime
        .function(ctx, "COMMON-LISP", "WARN")
        .ok_or(ObjectError::UndefinedFunction)?;
    let warn = FunctionObject::try_from(warn)?;
    let arguments = [message.get(), name.get()];
    call_builtin_natively(ctx, runtime, warn, &arguments, entry_codes).map(|_| ())
}
