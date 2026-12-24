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
//! any non-fixnum operand or fixnum overflow, so bignum promotion and mixed
//! float/ratio arithmetic behave identically whether or not the fast path
//! fires.
use std::ptr::NonNull;

use ncl_object::{BuiltinPackage, Word};
use ncl_sys::Thread;

use crate::object_fast::{Entry, call_generic};

/// Add two fixnums, falling back to the generic numeric tower on overflow or
/// a non-fixnum operand.
extern "C" fn native_add_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(sum) = x.checked_add(y)
    {
        let word = Word::fixnum(sum);
        if word.as_fixnum() == Some(sum) {
            return word;
        }
    }
    call_generic(thread, BuiltinPackage::CommonLisp, "+", [left, right])
}

/// Subtract two fixnums, falling back to the generic numeric tower on
/// overflow or a non-fixnum operand.
extern "C" fn native_sub_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(difference) = x.checked_sub(y)
    {
        let word = Word::fixnum(difference);
        if word.as_fixnum() == Some(difference) {
            return word;
        }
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

/// Multiply two fixnums, falling back to the generic numeric tower on
/// overflow or a non-fixnum operand.
extern "C" fn native_mul_fast(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if let (Some(x), Some(y)) = (left.as_fixnum(), right.as_fixnum())
        && let Some(product) = x.checked_mul(y)
    {
        let word = Word::fixnum(product);
        if word.as_fixnum() == Some(product) {
            return word;
        }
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
