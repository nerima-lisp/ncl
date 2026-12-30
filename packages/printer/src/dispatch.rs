//! The `*PRINT-PPRINT-DISPATCH*` table.
//!
//! A table is a list of `(type-specifier priority . function)` entries, newest
//! first, ending in the standard entry `(T)` that names no function.

use ncl_object::{
    Bignum, BuiltinArgs, DoubleFloat, HeapRootedWord, MultipleValues, ObjectError, ObjectRef,
    Ratio, Runtime, ThreadContext, Word, bignum_limbs, bignum_sign, car, cdr, classify_object,
    double_value, make_cons, ratio_denominator, ratio_numerator, rplaca, rplacd,
};

use crate::builtins::{funcall, variable_value};
use crate::type_error::specifier_type_error;

/// Build a dispatch table holding only the standard entry.
///
/// # Errors
///
/// Returns an [`ObjectError`] when an entry cannot be allocated.
pub fn default_table(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let entry = make_cons(ctx, runtime, Word::TRUE, Word::NIL)?;
    let entry = HeapRootedWord::new(ctx, entry)?;
    make_cons(ctx, runtime, entry.get(), Word::NIL)
}

/// `2^32`, the radix of a bignum limb.
const LIMB_RADIX: f64 = 4_294_967_296.0;

/// The value of an integer, double float or ratio as a float.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ObjectRef is non-exhaustive; other object kinds are not reals"
)]
pub fn real_value(ctx: &ThreadContext, value: Word) -> Option<f64> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(number) => {
            let high = i32::try_from(number >> u32::BITS).ok()?;
            let low = u32::try_from(number & i64::from(u32::MAX)).ok()?;
            Some(f64::from(high).mul_add(LIMB_RADIX, f64::from(low)))
        }
        ObjectRef::Bignum(number) => {
            let number = Bignum::from_word(number);
            let limbs = bignum_limbs(ctx, number).ok()?;
            let magnitude = limbs.into_iter().rev().fold(0.0, |value: f64, limb| {
                value.mul_add(LIMB_RADIX, f64::from(limb))
            });
            let negative = bignum_sign(ctx, number).ok()?;
            Some(if negative { -magnitude } else { magnitude })
        }
        ObjectRef::DoubleFloat(number) => double_value(ctx, DoubleFloat::from_word(number)).ok(),
        ObjectRef::Ratio(number) => {
            let ratio = Ratio::from_word(number);
            let numerator = real_value(ctx, ratio_numerator(ctx, ratio).ok()?)?;
            let denominator = real_value(ctx, ratio_denominator(ctx, ratio).ok()?)?;
            Some(numerator / denominator)
        }
        _ => None, // check-added-lines: allow(wildcard) only these are priorities and indentations
    }
}

/// Whether `object` is of the type `specifier`. A word that cannot be a type
/// specifier (neither a symbol nor a list) matches only itself.
fn matches(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: &HeapRootedWord,
    specifier: Word,
) -> Result<bool, ObjectError> {
    let is_specifier =
        specifier.is_cons() || matches!(classify_object(ctx, specifier), ObjectRef::Symbol(_));
    if specifier == Word::TRUE || (!is_specifier && specifier == object.get()) {
        return Ok(true);
    }
    let Some(typep) = runtime.function(ctx, "COMMON-LISP", "TYPEP") else {
        return Ok(false);
    };
    Ok(funcall(ctx, runtime, typep, &[object.get(), specifier])? != Word::NIL)
}

/// Return the function of the highest priority entry of `table` whose type
/// includes `object`, or `NIL`.
///
/// # Errors
///
/// Returns an [`ObjectError`] when `table` is not a list of entries or a type
/// test fails.
#[must_use = "the dispatch function is the result"]
pub fn pprint_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    table: Word,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, object)?;
    let cursor = HeapRootedWord::new(ctx, table)?;
    let best = HeapRootedWord::new(ctx, Word::NIL)?;
    let mut best_priority = f64::NEG_INFINITY;
    while cursor.get() != Word::NIL {
        let entry = car(ctx, cursor.get())?;
        let rest = cdr(ctx, entry)?;
        if rest.is_cons() {
            let priority = car(ctx, rest)?;
            let priority = real_value(ctx, priority).unwrap_or(0.0);
            let specifier = car(ctx, entry)?;
            let function = HeapRootedWord::new(ctx, cdr(ctx, rest)?)?;
            if priority > best_priority && matches(ctx, runtime, &object, specifier)? {
                best.set(function.get());
                best_priority = priority;
            }
        }
        cursor.set(cdr(ctx, cursor.get())?);
    }
    Ok(best.get())
}

/// Whether two type specifiers are `EQUAL`.
fn same_specifier(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    left: Word,
    right: Word,
) -> Result<bool, ObjectError> {
    if left == right {
        return Ok(true);
    }
    let Some(equal) = runtime.function(ctx, "COMMON-LISP", "EQUAL") else {
        return Ok(false);
    };
    Ok(funcall(ctx, runtime, equal, &[left, right])? != Word::NIL)
}

/// Remove the entries of `table` for `specifier`, keeping the table's identity.
/// The last cell stays: it holds the standard entry.
fn remove_entries(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: &HeapRootedWord,
    table: Word,
) -> Result<(), ObjectError> {
    let cursor = HeapRootedWord::new(ctx, table)?;
    while cursor.get() != Word::NIL {
        let entry = HeapRootedWord::new(ctx, car(ctx, cursor.get())?)?;
        let next = cdr(ctx, cursor.get())?;
        let other = car(ctx, entry.get())?;
        if next != Word::NIL
            && cdr(ctx, entry.get())?.is_cons()
            && same_specifier(ctx, runtime, other, specifier.get())?
        {
            let next = cdr(ctx, cursor.get())?;
            let following = car(ctx, next)?;
            rplaca(ctx, cursor.get(), following)?;
            let rest = cdr(ctx, next)?;
            rplacd(ctx, cursor.get(), rest)?;
        } else {
            cursor.set(cdr(ctx, cursor.get())?);
        }
    }
    Ok(())
}

/// Associate `function` with `type_specifier` in `table` at `priority`, or
/// remove the association when `function` is `NIL`. Returns the table, which is
/// `table` itself unless it was empty.
fn set_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    [type_specifier, function, priority, table]: [Word; 4],
) -> Result<Word, ObjectError> {
    let specifier = HeapRootedWord::new(ctx, type_specifier)?;
    let function = HeapRootedWord::new(ctx, function)?;
    let priority = HeapRootedWord::new(ctx, priority)?;
    let table = HeapRootedWord::new(ctx, table)?;
    remove_entries(ctx, runtime, &specifier, table.get())?;
    if function.get() == Word::NIL {
        return Ok(table.get());
    }
    let rest = make_cons(ctx, runtime, priority.get(), function.get())?;
    let rest = HeapRootedWord::new(ctx, rest)?;
    let entry = make_cons(ctx, runtime, specifier.get(), rest.get())?;
    let entry = HeapRootedWord::new(ctx, entry)?;
    if table.get() == Word::NIL {
        return make_cons(ctx, runtime, entry.get(), Word::NIL);
    }
    let first = car(ctx, table.get())?;
    let tail = cdr(ctx, table.get())?;
    let moved = make_cons(ctx, runtime, first, tail)?;
    rplaca(ctx, table.get(), entry.get())?;
    rplacd(ctx, table.get(), moved)?;
    Ok(table.get())
}

/// Associate `function` with `type_specifier` in `table` at priority zero.
///
/// # Errors
///
/// Returns an [`ObjectError`] when an entry cannot be allocated.
#[must_use = "the updated table is the result"]
pub fn set_pprint_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    type_specifier: Word,
    function: Word,
    table: Word,
) -> Result<Word, ObjectError> {
    set_entry(
        ctx,
        runtime,
        [type_specifier, function, Word::fixnum(0), table],
    )
}

/// Return a shallow copy of a dispatch table.
///
/// # Errors
///
/// Returns an [`ObjectError`] when an entry cannot be allocated.
#[must_use = "the copied table is the result"]
pub fn copy_pprint_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: Word,
) -> Result<Word, ObjectError> {
    let source = HeapRootedWord::new(ctx, table)?;
    let copied = HeapRootedWord::new(ctx, Word::NIL)?;
    let checkpoint = HeapRootedWord::new(ctx, table)?;
    let mut distance = 0_usize;
    let mut power = 1_usize;
    while source.get() != Word::NIL {
        let entry = car(ctx, source.get())?;
        copied.set(make_cons(ctx, runtime, entry, copied.get())?);
        source.set(cdr(ctx, source.get())?);
        distance += 1;
        if source.get() == checkpoint.get() {
            return Err(ObjectError::TypeError);
        }
        if distance == power {
            checkpoint.set(source.get());
            distance = 0;
            power = power.saturating_mul(2);
        }
    }
    let mut cursor = copied.get();
    let mut reversed = Word::NIL;
    while cursor != Word::NIL {
        let next = cdr(ctx, cursor)?;
        rplacd(ctx, cursor, reversed)?;
        reversed = cursor;
        cursor = next;
    }
    Ok(reversed)
}

fn current_table(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    variable_value(ctx, runtime, "*PRINT-PPRINT-DISPATCH*")
}

/// The function the current table dispatches `object` to, or `NIL`.
pub fn current_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, object)?;
    let table = current_table(ctx, runtime)?;
    pprint_dispatch(ctx, runtime, object.get(), table)
}

/// Whether `object` is a non-empty list that starts with an entry.
fn is_table(ctx: &ThreadContext, object: Word) -> Result<bool, ObjectError> {
    if !object.is_cons() {
        return Ok(false);
    }
    let rest = cdr(ctx, object)?;
    Ok(car(ctx, object)?.is_cons() && (rest == Word::NIL || rest.is_cons()))
}

pub fn copy_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let table = match args.get(0) {
        Some(Word::NIL) => default_table(ctx, runtime)?,
        Some(table) if is_table(ctx, table)? => table,
        Some(other) => {
            let table_type = ["CONS", "CONS", "LIST"].map(|name| ("COMMON-LISP", name));
            return Err(specifier_type_error(ctx, runtime, other, &table_type)?);
        }
        None => current_table(ctx, runtime)?,
    };
    copy_pprint_dispatch(ctx, runtime, table)
}

/// `PPRINT-DISPATCH`: the function and whether an entry was found. Without one,
/// the function prints its object as `PRINT-OBJECT` would.
pub fn lookup_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let table = match args.get(1) {
        Some(Word::NIL) => Word::NIL,
        Some(table) => table,
        None => current_table(ctx, runtime)?,
    };
    let mut function = pprint_dispatch(ctx, runtime, object.get(), table)?;
    let mut found = Word::TRUE;
    if function == Word::NIL {
        found = Word::NIL;
        function = runtime
            .function(ctx, "NCL-EXT", "%PPRINT-DEFAULT")
            .ok_or(ObjectError::UndefinedFunction)?;
    }
    values.set(&[function, found]);
    Ok(function)
}

/// `SET-PPRINT-DISPATCH`, which returns `NIL`.
pub fn set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let specifier = args.required(0)?;
    let function = args.required(1)?;
    let priority = args.get(2).unwrap_or(Word::fixnum(0));
    if real_value(ctx, priority).is_none() {
        return Err(ObjectError::TypeError);
    }
    let table = match args.get(3) {
        Some(table) => table,
        None => current_table(ctx, runtime)?,
    };
    if table == Word::NIL {
        return Err(ObjectError::TypeError);
    }
    set_entry(ctx, runtime, [specifier, function, priority, table])?;
    Ok(Word::NIL)
}
