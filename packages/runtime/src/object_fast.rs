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
    BuiltinIdentifier, BuiltinName, BuiltinPackage, FunctionObject, Package,
    Runtime as ObjectRuntime, ThreadContext, Word, push_heap_root, symbol_function,
};
use ncl_sys::{FunctionAddressError, Thread, with_native_context};

use crate::RuntimeError;
use crate::builtin_trampoline::{signal_builtin_error, unregister_heap_roots};
use crate::support::NativeInvocation;

/// `(registration name, entry address)`.
type Entry = (&'static str, Result<u64, FunctionAddressError>);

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
    package: &str,
    name: &str,
    mut arguments: [Word; N],
) -> Word {
    let Some(result) = with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let context = &mut *invocation.context;
        let object = invocation.object;
        let argument_tokens = arguments
            .iter_mut()
            .map(|word| push_heap_root(object, word))
            .collect::<Vec<_>>();
        let result = (|| {
            let Some(package) = object.find_package(context, package) else {
                context.set_pending(ncl_object::ObjectError::Layout);
                return Word::NIL.bits();
            };
            let Ok((symbol, _)) = Package::from_word(package).intern(context, object, name) else {
                context.set_pending(ncl_object::ObjectError::Layout);
                return Word::NIL.bits();
            };
            let Ok(function_word) = symbol_function(context, symbol) else {
                context.set_pending(ncl_object::ObjectError::Unbound);
                return Word::NIL.bits();
            };
            let Ok(function) = FunctionObject::try_from(function_word) else {
                context.set_pending(ncl_object::ObjectError::Unbound);
                return Word::NIL.bits();
            };
            match object.call_builtin_from_generated_code(context, function, &arguments) {
                Ok(value) => value.bits(),
                Err(error) => signal_builtin_error(context, object, error),
            }
        })();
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
    let entries = numeric::entries()
        .into_iter()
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
