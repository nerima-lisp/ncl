//! Fast native entries for compiled builtin call sites emitted as
//! `OpKind::Builtin` by `packages/compiler/front/src/lower/expr/builtin_call.rs`.
//!
//! These addresses are recorded in the runtime's builtin-address table
//! (`ncl_object::Runtime::register_builtin_address`) *in addition to*, not
//! instead of, the ordinary generic `ENTRY` every builtin function object
//! gets from `builtin_trampoline::install`. That split matters: the function
//! object's `ENTRY` slot is what indirect calls (`funcall`, `apply`, or a
//! compiled call sites without a matching fast builtin) jump through, so it
//! must stay the safe, arity-checked generic trampoline. Only matching direct
//! builtin call paths read this module's addresses.
//!
//! Each entry inlines a fixnum tag check and falls back to the same generic
//! `ncl_object::Runtime::call_builtin` dispatch `funcall`/`apply` already use
//! (`ncl-lib-numbers`'s `arithmetic::{add,sub,mul}`/`comparison::less`) for
//! any other operand or fixnum overflow, so bignum promotion and mixed
//! float/ratio arithmetic behave identically whether or not the fast path
//! fires.
//!
//! `+`, `-` and `*` also answer for two floats, with the operations the
//! generic builtins fold with. Every float is a binary64 object, whichever
//! format it was read in, and no float operation signals.
use std::ptr::NonNull;

use ncl_object::{BuiltinPackage, ThreadContext, Word, make_double, number_offset, widetag};
use ncl_sys::{Thread, with_native_context};

use crate::builtin_trampoline::signal_builtin_error;
use crate::object_fast::{Entry, call_generic};
use crate::support::NativeInvocation;

fn float_operands(context: &mut ThreadContext, left: Word, right: Word) -> Option<(f64, f64)> {
    let float = |tag: u8, payload: &[u64]| {
        let bits = payload.get(number_offset::DOUBLE_BITS).copied();
        bits.filter(|_| tag == widetag::DOUBLE_FLOAT)
            .map(f64::from_bits)
    };
    context.thread_access().read_followed(
        left,
        |tag, payload| Some((right, float(tag, payload)?)),
        |left, tag, payload| Some((left, float(tag, payload)?)),
    )
}

/// The result of `operate` on two floats, or `None` for any other operands.
///
/// The operands are read before the result is allocated, so a collection there
/// leaves no stale word behind. A failed allocation signals as it does in the
/// generic builtin.
fn on_floats(
    thread: NonNull<Thread>,
    left: Word,
    right: Word,
    operate: fn(f64, f64) -> f64,
) -> Option<Word> {
    with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let context = &mut *invocation.context;
        let object = invocation.object;
        let (left, right) = float_operands(context, left, right)?;
        Some(match make_double(context, object, operate(left, right)) {
            Ok(float) => float.as_word(),
            Err(error) => Word::from_bits(signal_builtin_error(context, object, error)),
        })
    })?
}

/// `+` folds from the integer 0, so the sum of two negative zeros is positive.
fn add_floats(left: f64, right: f64) -> f64 {
    0.0 + left + right
}

/// Add two fixnums or two floats, falling back to the generic numeric tower on overflow or
/// any other operand.
extern "C" fn native_add_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(sum) = x.checked_add(y)
    {
        let word = Word::fixnum(sum);
        if word.as_fixnum() == Some(sum) {
            return word;
        }
    }
    if let Some(float) = on_floats(thread, left, right, add_floats) {
        return float;
    }
    call_generic(thread, BuiltinPackage::CommonLisp, "+", [left, right])
}

/// Subtract two fixnums or two floats, falling back to the generic numeric tower on
/// overflow or any other operand.
extern "C" fn native_sub_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(difference) = x.checked_sub(y)
    {
        let word = Word::fixnum(difference);
        if word.as_fixnum() == Some(difference) {
            return word;
        }
    }
    if let Some(float) = on_floats(thread, left, right, |x, y| x - y) {
        return float;
    }
    call_generic(thread, BuiltinPackage::CommonLisp, "-", [left, right])
}

/// Increment a fixnum, falling back to generic addition on overflow or a
/// non-fixnum operand.
extern "C" fn native_one_plus_fast(thread: NonNull<Thread>, value: Word) -> Word {
    if let Some(integer) = value.as_fixnum()
        && let Some(sum) = integer.checked_add(1)
    {
        let word = Word::fixnum(sum);
        if word.as_fixnum() == Some(sum) {
            return word;
        }
    }
    call_generic(
        thread,
        BuiltinPackage::CommonLisp,
        "+",
        [value, Word::fixnum(1)],
    )
}

/// Decrement a fixnum, falling back to generic subtraction on overflow or a
/// non-fixnum operand.
extern "C" fn native_one_minus_fast(thread: NonNull<Thread>, value: Word) -> Word {
    if let Some(integer) = value.as_fixnum()
        && let Some(difference) = integer.checked_sub(1)
    {
        let word = Word::fixnum(difference);
        if word.as_fixnum() == Some(difference) {
            return word;
        }
    }
    call_generic(
        thread,
        BuiltinPackage::CommonLisp,
        "-",
        [value, Word::fixnum(1)],
    )
}

/// Multiply two fixnums or two floats, falling back to the generic numeric tower on
/// overflow or any other operand.
extern "C" fn native_mul_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(product) = x.checked_mul(y)
    {
        let word = Word::fixnum(product);
        if word.as_fixnum() == Some(product) {
            return word;
        }
    }
    if let Some(float) = on_floats(thread, left, right, |x, y| x * y) {
        return float;
    }
    call_generic(thread, BuiltinPackage::CommonLisp, "*", [left, right])
}

/// Compare two fixnums, falling back to the generic numeric tower for a
/// non-fixnum operand (floats, ratios, bignums).
extern "C" fn native_less_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum()) {
        return if x < y { Word::TRUE } else { Word::NIL };
    }
    call_generic(thread, BuiltinPackage::CommonLisp, "<", [left, right])
}

/// `(registration name, entry address)` for every entry of this module.
pub fn entries() -> [Entry; 6] {
    [
        ("+", ncl_sys::function_address!(native_add_fast)),
        ("-", ncl_sys::function_address!(native_sub_fast)),
        ("1+", ncl_sys::function_address!(native_one_plus_fast)),
        ("1-", ncl_sys::function_address!(native_one_minus_fast)),
        ("*", ncl_sys::function_address!(native_mul_fast)),
        ("<", ncl_sys::function_address!(native_less_fast)),
    ]
}

#[cfg(test)]
#[path = "arith_fast/float_allocation_tests.rs"]
mod float_allocation_tests;

#[cfg(test)]
mod tests {
    use std::ptr::NonNull;

    use super::{native_one_minus_fast, native_one_plus_fast};
    use ncl_object::Word;
    use ncl_sys::Thread;

    #[test]
    fn unary_entries_adjust_fixnums() {
        let mut context = Thread::new();
        let thread = NonNull::from(&mut context);

        assert_eq!(
            native_one_plus_fast(thread, Word::fixnum(41)),
            Word::fixnum(42)
        );
        assert_eq!(
            native_one_minus_fast(thread, Word::fixnum(-41)),
            Word::fixnum(-42)
        );
    }
}
