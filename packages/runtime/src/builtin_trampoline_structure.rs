//! The native entry of the `%STRUCTURE-MAKE` function object.
//!
//! It receives what the generic trampoline receives and roots the arguments
//! once. A call it leaves alone goes to the generic trampoline before anything
//! has changed.

use std::ptr::NonNull;

use ncl_object::Word;
use ncl_sys::{CodePtr, Thread};

use super::dispatch_impl::{dispatch, signal_builtin_error};
use super::{
    BuiltinIdentifier, BuiltinName, BuiltinPackage, NativeCallResult, ObjectRuntime, RuntimeError,
    ThreadContext, publish_stub,
};
use crate::support::NativeInvocation;

/// The most arguments, the layout number included, this entry takes itself.
const MAX_ARGUMENTS: usize = 8;

extern "C" fn structure_make(
    argc: u64,
    a0: u64,
    a1: u64,
    a2: u64,
    a3: u64,
    rest: u64,
    function_object: u64,
    thread_ptr: u64,
) -> NativeCallResult {
    let made = usize::try_from(thread_ptr)
        .ok()
        .and_then(|address| NonNull::new(std::ptr::without_provenance_mut::<Thread>(address)))
        .and_then(|thread| {
            ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
                make(invocation, argc, [a0, a1, a2, a3], rest)
            })
        })
        .flatten();
    let Some(result) = made else {
        return dispatch(argc, a0, a1, a2, a3, rest, function_object, thread_ptr);
    };
    result
}

fn make(
    invocation: &mut NativeInvocation<'_>,
    argc: u64,
    registers: [u64; 4],
    rest: u64,
) -> Option<NativeCallResult> {
    let context: &mut ThreadContext = invocation.context;
    let object: &ObjectRuntime = invocation.object;
    if context.is_unwinding() || context.thread_access().runtime_error_pending() {
        return None;
    }
    let count = usize::try_from(Word::from_bits(argc).as_fixnum()?).ok()?;
    let mut words = [Word::NIL; MAX_ARGUMENTS];
    let words = words.get_mut(..count).filter(|words| !words.is_empty())?;
    let (direct, extended) = words.split_at_mut(count.min(registers.len()));
    for (word, bits) in direct.iter_mut().zip(registers) {
        *word = Word::from_bits(bits);
    }
    if !extended.is_empty() {
        extended.copy_from_slice(&ncl_sys::copy_native_words(rest, extended.len()).ok()?);
    }
    let made = object
        .make_structure_from_words(context, words)
        .and_then(|structure| {
            context.set_values(&[structure]);
            context.set_multiple_value_area(&[structure])?;
            Ok(structure)
        });
    Some(match made {
        Ok(structure) => NativeCallResult {
            value: structure.bits(),
            count: 1,
        },
        Err(error) => {
            context.set_values(&[]);
            signal_builtin_error(context, object, error)
        }
    })
}

/// Give the registered `%STRUCTURE-MAKE` function its own native entry.
///
/// The returned [`CodePtr`] must be retained for the runtime's lifetime.
///
/// # Errors
/// Returns an error if the stub cannot be published or the function is missing.
pub fn install_structure_make(
    object: &ObjectRuntime,
    ctx: &ThreadContext,
) -> Result<CodePtr, RuntimeError> {
    let address = ncl_sys::function_address!(structure_make)
        .map_err(|error| RuntimeError::Native(error.to_string()))?;
    let code = publish_stub(address)?;
    object.set_builtin_entry(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("%STRUCTURE-MAKE"),
        ),
        code.address(),
    )?;
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::{MAX_ARGUMENTS, NativeInvocation, make, structure_make};
    use crate::Runtime;
    use ncl_object::{
        BuiltinIdentifier, BuiltinName, BuiltinPackage, Function, ObjectError, Word,
        function_entry, symbol_function,
    };

    fn entry_of(runtime: &Runtime, name: &'static str) -> Result<usize, ObjectError> {
        let identifier = BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
        let symbol = runtime
            .object
            .builtin_symbol(identifier)
            .ok_or(ObjectError::Unbound)?;
        let function = symbol_function(&runtime.context, symbol)?;
        function_entry(&runtime.context, Function::from_word(function))
    }

    #[test]
    fn the_function_object_has_its_own_entry() -> Result<(), Box<dyn std::error::Error>> {
        let runtime = Runtime::new()?;
        let generic = entry_of(&runtime, "%STRUCTURE-REF")?;
        assert_eq!(entry_of(&runtime, "%STRUCTURE-P")?, generic);
        assert_ne!(entry_of(&runtime, "%STRUCTURE-MAKE")?, generic);
        Ok(())
    }

    #[test]
    fn a_call_without_a_thread_or_context_returns_no_value()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut runtime = Runtime::new()?;
        let thread = runtime.context.thread_access().as_non_null().as_ptr();
        let one = Word::fixnum(1).bits();
        for address in [0, u64::try_from(thread.addr())?] {
            let result = structure_make(one, one, 0, 0, 0, 0, 0, address);
            assert_eq!((result.value, result.count), (Word::NIL.bits(), 0));
        }
        assert_eq!(runtime.context.take_pending(), None);
        Ok(())
    }

    #[test]
    fn a_call_outside_its_limits_is_left_alone() -> Result<(), Box<dyn std::error::Error>> {
        let mut runtime = Runtime::new()?;
        let mut invocation = NativeInvocation {
            object: &runtime.object,
            context: &mut runtime.context,
        };
        let above_limit = Word::fixnum(i64::try_from(MAX_ARGUMENTS)? + 1);
        for (argc, case) in [
            (Word::NIL, "not a count"),
            (Word::fixnum(-1), "negative"),
            (Word::fixnum(0), "no layout"),
            (Word::fixnum(5), "no rest area"),
            (above_limit, "above the limit"),
        ] {
            let result = make(&mut invocation, argc.bits(), [0; 4], 0);
            assert!(result.is_none(), "{case}");
        }
        invocation.context.set_pending(ObjectError::TypeError);
        assert!(make(&mut invocation, Word::fixnum(1).bits(), [0; 4], 0).is_none());
        assert_eq!(
            invocation.context.take_pending(),
            Some(ObjectError::TypeError)
        );
        Ok(())
    }
}
