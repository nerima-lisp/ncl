//! Common Lisp symbol and symbol-cell builtins.

#[path = "make_symbol.rs"]
mod make_symbol;
#[path = "predicates.rs"]
mod predicates;
#[path = "symbol_registration.rs"]
mod symbol_registration;

use crate::argument_errors::type_error;
use crate::introspection::string_designator_text;
use ncl_object::{
    Arity, Bignum, Builtin, BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, CellError, LambdaList, LispError, MultipleValues, ObjectError, ObjectRef,
    ObjectType, Package, Parameter, ParameterType, Runtime, ThreadContext, Word, bignum_limbs,
    bignum_sign, car, cdr, make_bignum_from_i128, make_bignum_from_limbs, make_string, make_symbol,
    set_symbol_plist, set_symbol_special, set_symbol_value, symbol_function,
    symbol_is_special_operator, symbol_name, symbol_package, symbol_plist, symbol_value,
};

fn with_rooted_words<T>(
    ctx: &mut ThreadContext,
    words: &mut [Word],
    f: impl FnOnce(&mut ThreadContext, &mut [Word]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let tokens = words
        .iter_mut()
        .map(|word| ncl_object::push_root(ctx, word))
        .collect::<Vec<_>>();
    let result = f(ctx, words);
    let mut cleanup_error = None;
    for token in tokens.into_iter().rev() {
        if !ncl_object::pop_root(ctx, token) {
            cleanup_error = Some(ObjectError::Layout);
        }
    }
    match (result, cleanup_error) {
        (Err(error), _) | (Ok(_), Some(error)) => Err(error),
        (Ok(value), None) => Ok(value),
    }
}

fn symbol(ctx: &mut ThreadContext, word: Word) -> Result<Word, ObjectError> {
    if matches!(ncl_object::classify_object(ctx, word), ObjectRef::Symbol(_)) {
        Ok(word)
    } else {
        Err(type_error(ctx, word, ObjectType::Symbol))
    }
}

fn symbol_arg(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<Word, ObjectError> {
    symbol(ctx, args.required(0)?)
}

fn boundp(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    Ok(predicates::bool_word(
        symbol_value(ctx, symbol)? != Word::UNBOUND, // check-added-lines: allow(unbound) unbound cell test
    ))
}

fn fboundp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if args.required(0)?.is_cons() {
        let (name, _) = ncl_object::function_name_base(ctx, runtime, args.required(0)?)?;
        return Ok(predicates::bool_word(
            runtime.setf_function(ctx, name)?.is_some(),
        ));
    }
    let symbol = symbol_arg(ctx, args)?;
    Ok(predicates::bool_word(
        symbol_is_special_operator(ctx, symbol)? || symbol_function(ctx, symbol)? != Word::UNBOUND, // check-added-lines: allow(unbound) unbound cell test
    ))
}

fn special_operator_p(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    symbol_is_special_operator(ctx, symbol).map(predicates::bool_word)
}

fn copy_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let source = symbol_arg(ctx, args)?;
    let copy_properties = args.get(1).unwrap_or(Word::NIL) != Word::NIL;
    ncl_object::with_roots(ctx, &[source], |ctx, roots| {
        let source = roots.first().ok_or(ObjectError::Layout)?;
        let name = symbol_name(ctx, source.get())?;
        let copy = make_symbol(ctx, runtime, name)?;
        if copy_properties {
            ctx.write_object_slot(
                copy,
                ncl_object::symbol_offset::VALUE,
                symbol_value(ctx, source.get())?,
            )?;
            ctx.write_object_slot(
                copy,
                ncl_object::symbol_offset::FUNCTION,
                symbol_function(ctx, source.get())?,
            )?;
            ctx.write_object_slot(
                copy,
                ncl_object::symbol_offset::PLIST,
                symbol_plist(ctx, source.get())?,
            )?;
        }
        Ok(copy)
    })
}

fn cell_set(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    slot: usize,
    value: Word,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    ctx.write_object_slot(symbol, slot, value)?;
    Ok(symbol)
}

fn fmakunbound(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if args.required(0)?.is_cons() {
        let mut name = args.required(0)?;
        return ncl_object::with_root(ctx, &mut name, |ctx, name| {
            let (base, _) = ncl_object::function_name_base(ctx, runtime, *name)?;
            runtime.remove_setf_function(ctx, base)?;
            Ok(*name)
        });
    }
    let symbol = cell_set(
        ctx,
        args,
        ncl_object::symbol_offset::FUNCTION,
        Word::UNBOUND,
    )?;
    if ncl_object::symbol_is_macro(ctx, symbol)? {
        ncl_object::set_symbol_macro(ctx, symbol, false)?;
    }
    Ok(symbol)
}

fn makunbound(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    set_symbol_value(ctx, symbol, Word::UNBOUND)?;
    Ok(symbol)
}

fn set(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    let value = args.required(1)?;
    set_symbol_value(ctx, symbol, value)?;
    Ok(value)
}

fn symbol_function_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    let function = symbol_function(ctx, symbol)?;
    // check-added-lines: allow(unbound) unbound cell test
    if function == Word::UNBOUND {
        ctx.set_pending_lisp_error(LispError::CellError(CellError::UndefinedFunction {
            name: symbol,
        }));
        return Err(ObjectError::UndefinedFunction);
    }
    Ok(function)
}

fn symbol_name_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    symbol_name(ctx, symbol)
}

fn symbol_package_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    symbol_package(ctx, symbol)
}

fn symbol_plist_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    symbol_plist(ctx, symbol)
}

fn set_symbol_plist_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    let symbol = symbol(ctx, args.required(1)?)?;
    set_symbol_plist(ctx, symbol, value).map(|()| value)
}

fn symbol_value_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    ncl_object::bound_symbol_value(ctx, symbol)
}

fn get(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    let indicator = args.required(1)?;
    let mut plist = symbol_plist(ctx, symbol)?;
    while plist != Word::NIL {
        if car(ctx, plist)? == indicator {
            let pair = cdr(ctx, plist)?;
            return car(ctx, pair);
        }
        let pair = cdr(ctx, plist)?;
        plist = cdr(ctx, pair)?;
    }
    Ok(args.get(2).unwrap_or(Word::NIL))
}

fn remprop(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = symbol_arg(ctx, args)?;
    let indicator = args.required(1)?;
    let mut plist = symbol_plist(ctx, symbol)?;
    let mut previous = Word::NIL;
    while plist != Word::NIL {
        let pair = cdr(ctx, plist)?;
        let next = cdr(ctx, pair)?;
        if car(ctx, plist)? == indicator {
            if previous == Word::NIL {
                ctx.write_object_slot(symbol, ncl_object::symbol_offset::PLIST, next)?;
            } else {
                ncl_object::rplacd(ctx, previous, next)?;
            }
            return Ok(Word::TRUE);
        }
        previous = cdr(ctx, plist)?;
        plist = next;
    }
    Ok(Word::NIL)
}

fn gensym(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (prefix, suffix) = match args.get(0) {
        None => ("G".to_owned(), next_gensym_counter(ctx, runtime)?),
        Some(word) => match ncl_object::classify_object(ctx, word) {
            ObjectRef::String(_) => (
                string_designator_text(ctx, word)?,
                next_gensym_counter(ctx, runtime)?,
            ),
            ObjectRef::Fixnum(value) if value >= 0 => ("G".to_owned(), value.to_string()),
            ObjectRef::Bignum(value) => {
                let value = Bignum::from_word(value);
                if bignum_sign(ctx, value)? {
                    return Err(type_error(ctx, word, ObjectType::String));
                }
                ("G".to_owned(), nonnegative_bignum_decimal(ctx, value)?)
            }
            _ => return Err(type_error(ctx, word, ObjectType::String)), // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive.
        },
    };
    let name = make_string(
        ctx,
        runtime,
        &format!("{prefix}{suffix}").chars().collect::<Vec<_>>(),
    )?;
    let mut roots = [name];
    with_rooted_words(ctx, &mut roots, |ctx, roots| {
        make_symbol(ctx, runtime, roots[0])
    })
}

fn nonnegative_bignum_decimal(ctx: &ThreadContext, value: Bignum) -> Result<String, ObjectError> {
    let limbs = bignum_limbs(ctx, value)?;
    let mut digits = vec![0_u8];
    for limb in limbs.into_iter().rev() {
        let mut carry = u64::from(limb);
        for digit in &mut digits {
            let current = u64::from(*digit) * (1_u64 << 32) + carry;
            *digit = (current % 10) as u8; // check-added-lines: allow(as-cast) the remainder is below 10.
            carry = current / 10;
        }
        while carry != 0 {
            digits.push((carry % 10) as u8); // check-added-lines: allow(as-cast) the remainder is below 10.
            carry /= 10;
        }
    }
    Ok(digits
        .into_iter()
        .rev()
        .map(|digit| char::from(b'0' + digit))
        .collect())
}

fn next_gensym_counter(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<String, ObjectError> {
    let common = Package::from_word(
        runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::Layout)?,
    );
    let (counter_symbol, _) = common.intern(ctx, runtime, "*GENSYM-COUNTER*")?;
    let counter = symbol_value(ctx, counter_symbol)?;
    let (suffix, next) = match ncl_object::classify_object(ctx, counter) {
        ObjectRef::Fixnum(value) if value >= 0 => {
            let next = value + 1;
            let next_word = Word::fixnum(next);
            let next_word = if next_word.as_fixnum() == Some(next) {
                next_word
            } else {
                make_bignum_from_i128(ctx, runtime, i128::from(next))?.into()
            };
            (value.to_string(), next_word)
        }
        ObjectRef::Bignum(value) => {
            let value = Bignum::from_word(value);
            if bignum_sign(ctx, value)? {
                return Err(type_error(ctx, counter, ObjectType::Fixnum));
            }
            let suffix = nonnegative_bignum_decimal(ctx, value)?;
            let mut limbs = bignum_limbs(ctx, value)?;
            let mut carry = true;
            for limb in &mut limbs {
                let (sum, overflow) = limb.overflowing_add(1);
                *limb = sum;
                if !overflow {
                    carry = false;
                    break;
                }
            }
            if carry {
                limbs.push(1);
            }
            (
                suffix,
                make_bignum_from_limbs(ctx, runtime, false, &limbs)?.into(),
            )
        }
        _ => return Err(type_error(ctx, counter, ObjectType::Fixnum)), // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive.
    };
    set_symbol_value(ctx, counter_symbol, next)?;
    Ok(suffix)
}

fn package_arg(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Package, ObjectError> {
    super::introspection::package_designator(ctx, runtime, word)
}

fn gentemp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let prefix = if let Some(word) = args.get(0) {
        if !matches!(ncl_object::classify_object(ctx, word), ObjectRef::String(_)) {
            return Err(type_error(ctx, word, ObjectType::String));
        }
        string_designator_text(ctx, word)?
    } else {
        "T".to_owned()
    };
    let package_word = if let Some(word) = args.get(1) {
        word
    } else {
        runtime.ensure_package(ctx, "COMMON-LISP-USER")?
    };
    let mut package = package_arg(ctx, runtime, package_word)?.as_word();
    with_rooted_words(ctx, std::slice::from_mut(&mut package), |ctx, package| {
        loop {
            let counter = next_gensym_counter(ctx, runtime)?;
            let name = format!("{prefix}{counter}");
            let mut roots = [make_string(
                ctx,
                runtime,
                &name.chars().collect::<Vec<_>>(),
            )?];
            if with_rooted_words(ctx, &mut roots, |ctx, roots| {
                let package_word = package.first().copied().ok_or(ObjectError::Layout)?;
                let name_word = roots.first().copied().ok_or(ObjectError::Layout)?;
                Ok(Package::from_word(package_word)
                    .find_symbol(ctx, name_word)?
                    .is_some())
            })? {
                continue;
            }
            let package_word = package.first().copied().ok_or(ObjectError::Layout)?;
            let (symbol, _) = Package::from_word(package_word).intern(ctx, runtime, &name)?;
            return Ok(symbol);
        }
    })
}

/// Register Common Lisp symbol builtins.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    symbol_registration::register(runtime)
}

#[cfg(test)]
#[path = "tests/symbols.rs"]
mod tests;
