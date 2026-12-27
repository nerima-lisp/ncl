//! Comparison, integer, type-test and cons-store entries.

use std::ptr::NonNull;

use ncl_object::{
    BuiltinPackage, ObjectError, ObjectRef, ThreadContext, Word, classify_object, rplaca, rplacd,
};
use ncl_sys::{FunctionAddressError, Thread, with_native_context};

use super::{call_generic, in_context};
use crate::support::NativeInvocation;

const fn boolean(value: bool) -> Word {
    if value { Word::TRUE } else { Word::NIL }
}

/// An entry that answers from `$answer` when it is `Some`, and otherwise
/// calls the generic `$name`.
macro_rules! unary {
    ($entry:ident, $name:literal, |$value:ident| $answer:expr) => {
        extern "C" fn $entry(thread: NonNull<Thread>, $value: Word) -> Word {
            let answer: Option<Word> = $answer;
            let Some(word) = answer else {
                return call_generic(thread, BuiltinPackage::CommonLisp, $name, [$value]);
            };
            word
        }
    };
}

macro_rules! binary {
    ($entry:ident, $name:literal, |$left:ident, $right:ident| $answer:expr) => {
        extern "C" fn $entry(thread: NonNull<Thread>, $left: Word, $right: Word) -> Word {
            let answer: Option<Word> = $answer;
            let Some(word) = answer else {
                return call_generic(thread, BuiltinPackage::CommonLisp, $name, [$left, $right]);
            };
            word
        }
    };
}

fn fixnums(left: Word, right: Word) -> Option<(i64, i64)> {
    Some((left.as_fixnum()?, right.as_fixnum()?))
}

/// Floored remainder. `None` for a zero divisor.
fn floored_remainder(dividend: i64, divisor: i64) -> Option<i64> {
    let remainder = dividend.checked_rem(divisor)?;
    let adjust = remainder != 0 && (remainder < 0) != (divisor < 0);
    Some(if adjust {
        remainder + divisor
    } else {
        remainder
    })
}

binary!(equal, "=", |l, r| fixnums(l, r)
    .map(|(x, y)| boolean(x == y)));
binary!(not_equal, "/=", |l, r| fixnums(l, r)
    .map(|(x, y)| boolean(x != y)));
binary!(greater, ">", |l, r| fixnums(l, r)
    .map(|(x, y)| boolean(x > y)));
binary!(greater_equal, ">=", |l, r| fixnums(l, r)
    .map(|(x, y)| boolean(x >= y)));
binary!(less_equal, "<=", |l, r| fixnums(l, r)
    .map(|(x, y)| boolean(x <= y)));

binary!(logand, "LOGAND", |l, r| fixnums(l, r)
    .map(|(x, y)| Word::fixnum(x & y)));
binary!(logior, "LOGIOR", |l, r| fixnums(l, r)
    .map(|(x, y)| Word::fixnum(x | y)));
binary!(logxor, "LOGXOR", |l, r| fixnums(l, r)
    .map(|(x, y)| Word::fixnum(x ^ y)));
binary!(rem, "REM", |l, r| fixnums(l, r)
    .and_then(|(x, y)| x.checked_rem(y))
    .map(Word::fixnum));
binary!(modulo, "MOD", |l, r| fixnums(l, r)
    .and_then(|(x, y)| floored_remainder(x, y))
    .map(Word::fixnum));

unary!(zerop, "ZEROP", |v| v.as_fixnum().map(|x| boolean(x == 0)));
unary!(plusp, "PLUSP", |v| v.as_fixnum().map(|x| boolean(x > 0)));
unary!(minusp, "MINUSP", |v| v.as_fixnum().map(|x| boolean(x < 0)));
unary!(oddp, "ODDP", |v| v.as_fixnum().map(|x| boolean(x & 1 != 0)));
unary!(evenp, "EVENP", |v| v
    .as_fixnum()
    .map(|x| boolean(x & 1 == 0)));
unary!(code_char, "CODE-CHAR", |v| v
    .as_fixnum()
    .and_then(|code| u32::try_from(code).ok())
    .filter(|code| *code <= u32::from(char::MAX))
    .map(|code| char::from_u32(code).map_or(Word::NIL, |value| {
        Word::character(u32::from(value))
    })));

binary!(eq, "EQ", |l, r| Some(boolean(l == r)));
/// Distinct words are `EQL` only as two numbers of equal value, which the
/// generic builtin compares.
extern "C" fn eql(thread: NonNull<Thread>, left: Word, right: Word) -> Word {
    if left == right {
        return Word::TRUE;
    }
    let decided = in_context(thread, |context| {
        let number = |word| {
            matches!(
                classify_object(context, word),
                ObjectRef::Fixnum(_)
                    | ObjectRef::Bignum(_)
                    | ObjectRef::Ratio(_)
                    | ObjectRef::DoubleFloat(_)
                    | ObjectRef::Complex(_)
            )
        };
        (!number(left) || !number(right)).then_some(Word::NIL)
    });
    let Some(word) = decided else {
        return call_generic(thread, BuiltinPackage::CommonLisp, "EQL", [left, right]);
    };
    word
}
unary!(null, "NULL", |v| Some(boolean(v == Word::NIL)));
unary!(not, "NOT", |v| Some(boolean(v == Word::NIL)));
unary!(atom, "ATOM", |v| Some(boolean(!v.is_cons())));
unary!(consp, "CONSP", |v| Some(boolean(v.is_cons())));

type Store = fn(&mut ThreadContext, Word, Word) -> Result<Word, ObjectError>;

fn store_cons(
    thread: NonNull<Thread>,
    name: &'static str,
    store: Store,
    cons: Word,
    value: Word,
) -> Word {
    let stored = if cons.is_cons() {
        with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
            store(invocation.context, cons, value)
        })
    } else {
        None
    };
    let Some(Ok(word)) = stored else {
        return call_generic(thread, BuiltinPackage::CommonLisp, name, [cons, value]);
    };
    word
}

extern "C" fn store_car(thread: NonNull<Thread>, cons: Word, value: Word) -> Word {
    store_cons(thread, "RPLACA", rplaca, cons, value)
}

extern "C" fn store_cdr(thread: NonNull<Thread>, cons: Word, value: Word) -> Word {
    store_cons(thread, "RPLACD", rplacd, cons, value)
}

/// `(registration name, entry address)` for every entry of this module.
pub(super) fn entries() -> [(&'static str, Result<u64, FunctionAddressError>); 24] {
    [
        ("%=-2", ncl_sys::function_address!(equal)),
        ("%/=-2", ncl_sys::function_address!(not_equal)),
        ("%>-2", ncl_sys::function_address!(greater)),
        ("%>=-2", ncl_sys::function_address!(greater_equal)),
        ("%<=-2", ncl_sys::function_address!(less_equal)),
        ("%LOGAND-2", ncl_sys::function_address!(logand)),
        ("%LOGIOR-2", ncl_sys::function_address!(logior)),
        ("%LOGXOR-2", ncl_sys::function_address!(logxor)),
        ("%REM-2", ncl_sys::function_address!(rem)),
        ("%MOD-2", ncl_sys::function_address!(modulo)),
        ("%ZEROP-1", ncl_sys::function_address!(zerop)),
        ("%PLUSP-1", ncl_sys::function_address!(plusp)),
        ("%MINUSP-1", ncl_sys::function_address!(minusp)),
        ("%ODDP-1", ncl_sys::function_address!(oddp)),
        ("%EVENP-1", ncl_sys::function_address!(evenp)),
        ("%CODE-CHAR-1", ncl_sys::function_address!(code_char)),
        ("%EQ-2", ncl_sys::function_address!(eq)),
        ("%EQL-2", ncl_sys::function_address!(eql)),
        ("%NULL-1", ncl_sys::function_address!(null)),
        ("%NOT-1", ncl_sys::function_address!(not)),
        ("%ATOM-1", ncl_sys::function_address!(atom)),
        ("%CONSP-1", ncl_sys::function_address!(consp)),
        ("%RPLACA-2", ncl_sys::function_address!(store_car)),
        ("%RPLACD-2", ncl_sys::function_address!(store_cdr)),
    ]
}
