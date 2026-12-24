//! Native entries for the builtins compiled code calls directly, registered
//! beside the generic `ENTRY` of each function object (see `arith_fast`).
//!
//! An entry answers by itself only when the argument tags decide the result,
//! without allocating or polling a safepoint. Every other call goes to the
//! generic builtin, so conditions are the same on both paths.

mod array;
mod numeric;
mod structure;
mod words;

use std::ptr::NonNull;

use ncl_object::{
    BuiltinIdentifier, BuiltinName, BuiltinPackage, FunctionObject, Runtime as ObjectRuntime,
    ThreadContext, Word, push_heap_root, symbol_function,
};
use ncl_sys::{FunctionAddressError, Thread, with_native_context};

use crate::RuntimeError;
use crate::builtin_trampoline::{arith_entries, signal_builtin_error, unregister_heap_roots};
use crate::support::NativeInvocation;

/// `(registration name, entry address)`.
pub type Entry = (&'static str, Result<u64, FunctionAddressError>);

/// Run `answer` on the thread's object context. `None` sends the entry to the
/// generic builtin.
fn in_context<T>(
    thread: NonNull<Thread>,
    answer: impl FnOnce(&mut ThreadContext) -> Option<T>,
) -> Option<T> {
    with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        answer(invocation.context)
    })?
}

/// Call the generic `package` `name` builtin with rooted arguments,
/// returning `Word::NIL` (with a pending condition recorded on the context)
/// when the native context is unavailable or the call itself fails.
pub fn call_generic<const N: usize>(
    thread: NonNull<Thread>,
    package: BuiltinPackage,
    name: &'static str,
    mut arguments: [Word; N],
) -> Word {
    let Some(result) = with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let context = &mut *invocation.context;
        let object = invocation.object;
        let argument_tokens = arguments
            .iter_mut()
            .map(|word| push_heap_root(object, word))
            .collect::<Vec<_>>();
        let function = object
            .builtin_symbol(BuiltinIdentifier::new(package, BuiltinName::new(name)))
            .and_then(|symbol| symbol_function(context, symbol).ok())
            .and_then(|word| FunctionObject::try_from(word).ok());
        let result = if let Some(function) = function {
            match object.call_builtin_from_generated_code(context, function, &arguments) {
                Ok(value) => value.bits(),
                Err(error) => signal_builtin_error(context, object, error),
            }
        } else {
            context.set_pending(ncl_object::ObjectError::Unbound);
            Word::NIL.bits()
        };
        let arguments_popped = unregister_heap_roots(object, argument_tokens.into_iter().rev());
        if arguments_popped.is_err() {
            context.set_pending(ncl_object::ObjectError::RootStackCorrupted);
            return Word::NIL.bits();
        }
        result
    }) else {
        return Word::NIL;
    };
    Word::from_bits(result)
}

/// Publish the entries of this module under their registration names.
///
/// # Errors
/// Returns an error if an entry's address does not fit the runtime's
/// address representation.
pub fn install(object: &ObjectRuntime) -> Result<(), RuntimeError> {
    let entries = arith_entries()
        .into_iter()
        .chain(numeric::entries())
        .chain(array::entries())
        .chain(structure::entries());
    for (name, address) in entries {
        let address = address.map_err(|error| RuntimeError::Native(error.to_string()))?;
        let address = usize::try_from(address)
            .map_err(|_| RuntimeError::Native("fast entry address overflow".to_owned()))?;
        object.register_builtin_address(
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            address,
        );
    }
    Ok(())
}
