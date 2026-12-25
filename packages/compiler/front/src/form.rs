//! Reading `ncl-object` values as AST data.
//!
//! The reader produces `Word` values and the AST stores none, so these helpers
//! walk a form and convert it to [`Literal`] and [`SymbolRef`] values.

use std::collections::HashMap;

use ncl_arrays::{array_element_type, array_row_major_ref};
use ncl_object::{
    Bignum, Complex, DoubleFloat, Function, Instance, ObjectRef, Package, Ratio, Runtime,
    ThreadContext, Word, array_dimensions, bignum_limbs, bignum_sign, car, cdr, classify,
    classify_object, complex_imag, complex_real, double_value, instance_class, ratio_denominator,
    ratio_numerator, simple_vector_length, simple_vector_ref, slot_ref,
    specialized_array_element_type, string_length, string_ref, symbol_name, symbol_package,
};

use crate::error::FrontError;
use crate::literal::{Literal, NumberLiteral};
use crate::symbols::SymbolRef;

mod identity;

pub use identity::UninternedTable;

/// Classify a word by its lowtag first, falling back to the widetag.
///
/// [`ncl_object::classify_object`] reads a widetag for every word, including
/// conses and immediates, where no object header exists, so it reports a
/// garbage widetag for them. This helper consults the lowtag first and reads a
/// widetag only for a general heap pointer.
#[must_use]
pub fn classify_form(ctx: &ThreadContext, word: Word) -> ObjectRef {
    match classify(word) {
        ObjectRef::Other { .. } => classify_object(ctx, word),
        other => other,
    }
}

/// Read a string word as an owned Rust string.
///
/// # Errors
///
/// Returns [`FrontError::Object`] when the word is not a string.
pub fn word_string(ctx: &ThreadContext, word: Word) -> Result<String, FrontError> {
    let length = string_length(ctx, word)?;
    let mut characters = String::with_capacity(length);
    for index in 0..length {
        characters.push(string_ref(ctx, word, index)?);
    }
    Ok(characters)
}

/// Collect the elements of a proper list.
///
/// # Errors
///
/// Returns [`FrontError::ImproperList`] when the list is dotted or
/// circular, and [`FrontError::Object`] when the object layer rejects a cell.
pub fn list(ctx: &mut ThreadContext, word: Word) -> Result<Vec<Word>, FrontError> {
    let mut elements = Vec::new();
    let mut cursor = word;
    let mut checkpoint = word;
    while cursor != Word::NIL {
        if !cursor.is_cons() {
            return Err(FrontError::ImproperList);
        }
        elements.push(car(ctx, cursor)?);
        cursor = cdr(ctx, cursor)?;
        if cursor == checkpoint {
            return Err(FrontError::ImproperList);
        }
        if elements.len().is_power_of_two() {
            checkpoint = cursor;
        }
    }
    Ok(elements)
}

/// Convert a symbol word into a [`SymbolRef`].
///
/// A symbol whose home package was deleted has no name that finds it again, so
/// it is identified like an uninterned one.
///
/// # Errors
///
/// Returns [`FrontError::Object`] when the word is not a symbol.
pub fn symbol_ref(
    ctx: &mut ThreadContext,
    table: &mut UninternedTable,
    word: Word,
) -> Result<SymbolRef, FrontError> {
    if word == Word::NIL {
        return Ok(SymbolRef::interned("COMMON-LISP", "NIL"));
    }
    let name = word_string(ctx, symbol_name(ctx, word)?)?;
    let mut package = symbol_package(ctx, word)?;
    if package != Word::NIL {
        package = Package::from_word(package).name(ctx)?;
    }
    if package == Word::NIL {
        let identity = table.identity(ctx, word)?;
        return Ok(SymbolRef::uninterned(name, identity));
    }
    let package = word_string(ctx, package)?;
    Ok(SymbolRef::interned(package, name))
}

/// Convert a form word into a [`Literal`].
///
/// # Errors
///
/// Returns [`FrontError::UnsupportedLiteral`] for an object the frozen literal
/// set cannot represent, such as one that contains itself, and [`FrontError::Object`] when the object layer
/// rejects a sub-object.
pub fn literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    if contains_itself(ctx, word)? {
        return Err(FrontError::UnsupportedLiteral);
    }
    convert(ctx, runtime, table, word)
}

/// Whether `word`, or an object reachable from it through conses and arrays,
/// contains itself.
///
/// Each object is entered once, which ends the walk; an object shared without
/// a cycle has been left by the time the walk meets it again.
fn contains_itself(ctx: &ThreadContext, word: Word) -> Result<bool, FrontError> {
    // check-added-lines: allow(word-table) no collection can move an object during the walk
    let mut entered: HashMap<Word, bool> = HashMap::new();
    let mut pending = vec![(word, false)];
    while let Some((object, leaving)) = pending.pop() {
        if leaving {
            entered.insert(object, false);
            continue;
        }
        if let Some(open) = entered.get(&object) {
            if *open {
                return Ok(true);
            }
            continue;
        }
        let elements = literal_elements(ctx, object)?;
        if !elements.is_empty() {
            entered.insert(object, true);
            pending.push((object, true));
            pending.extend(elements.into_iter().map(|element| (element, false)));
        }
    }
    Ok(false)
}

/// The objects that [`convert`] visits below a cons or an array.
fn literal_elements(ctx: &ThreadContext, word: Word) -> Result<Vec<Word>, FrontError> {
    if word.is_cons() {
        return Ok(vec![cdr(ctx, word)?, car(ctx, word)?]);
    }
    if !matches!(
        classify_form(ctx, word),
        ObjectRef::SimpleVector(_) | ObjectRef::Array(_) | ObjectRef::SpecializedArray(_)
    ) {
        return Ok(Vec::new());
    }
    let length = array_dimensions(ctx, word)?.iter().product();
    (0..length)
        .map(|index| array_row_major_ref(ctx, word, index).map_err(FrontError::from))
        .collect()
}

fn convert(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    if word == Word::NIL {
        return Ok(Literal::Nil);
    }
    if word == Word::TRUE {
        return Ok(Literal::T);
    }
    match classify_form(ctx, word) {
        ObjectRef::Fixnum(value) => Ok(Literal::fixnum(value)),
        ObjectRef::Character(value) => Ok(Literal::Character(value)),
        ObjectRef::Symbol(symbol) => symbol_literal(ctx, table, symbol),
        ObjectRef::Package(package) => Package::from_word(package)
            .name(ctx)
            .map_err(FrontError::from)
            .and_then(|name| {
                if name == Word::NIL {
                    Err(FrontError::DeletedPackageLiteral)
                } else {
                    word_string(ctx, name).map(Literal::Package)
                }
            }),
        ObjectRef::Cons(_) => list_literal(ctx, runtime, table, word),
        ObjectRef::String(_) => {
            let characters = word_characters(ctx, word)?;
            let identity = table.string_identity(ctx, word)?;
            Ok(Literal::SharedString {
                identity,
                characters,
            })
        }
        ObjectRef::SimpleVector(_) => vector_literal(ctx, runtime, table, word),
        ObjectRef::SpecializedArray(array) => specialized_array_literal(ctx, runtime, table, array),
        ObjectRef::Array(_) if !table.holds_constants => array_literal(ctx, runtime, table, word),
        ObjectRef::Array(_)
        | ObjectRef::HashTable(_)
        | ObjectRef::Structure(_)
        | ObjectRef::Readtable(_)
        | ObjectRef::Stream(_)
            if table.holds_constants =>
        {
            held_literal(ctx, table, word)
        }
        ObjectRef::Function(_) | ObjectRef::Closure(_) => {
            match global_function_name(ctx, table, word) {
                // A function without a global name can only be referred to itself.
                Err(FrontError::UnsupportedLiteral) if table.holds_constants => {
                    held_literal(ctx, table, word)
                }
                name => name.map(Literal::GlobalFunction),
            }
        }
        ObjectRef::Instance(_) => pathname_literal(ctx, runtime, table, word),
        ObjectRef::Bignum(_)
        | ObjectRef::Ratio(_)
        | ObjectRef::DoubleFloat(_)
        | ObjectRef::Complex(_) => Ok(Literal::Number(number_literal(ctx, word)?)),
        _ => Err(FrontError::UnsupportedLiteral),
    }
}

pub(crate) fn global_function_name(
    ctx: &mut ThreadContext,
    table: &mut UninternedTable,
    word: Word,
) -> Result<SymbolRef, FrontError> {
    if matches!(classify_form(ctx, word), ObjectRef::Closure(_))
        && ncl_object::closure_ref(ctx, Function::from_word(word), 0).is_ok()
    {
        return Err(FrontError::UnsupportedLiteral);
    }
    ncl_object::function_name(ctx, Function::from_word(word))
        .map_err(FrontError::from)
        .and_then(|name| {
            if name == Word::NIL || !matches!(classify_form(ctx, name), ObjectRef::Symbol(_)) {
                return Err(FrontError::UnsupportedLiteral);
            }
            ncl_object::symbol_function(ctx, name)
                .map_err(FrontError::from)
                .and_then(|function| {
                    if function != word {
                        return Err(FrontError::UnsupportedLiteral);
                    }
                    let name = symbol_ref(ctx, table, name)?;
                    if name.is_uninterned() {
                        return Err(FrontError::UnsupportedLiteral);
                    }
                    Ok(name)
                })
        })
}

fn pathname_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let instance = Instance::from_word(word);
    let class = instance_class(ctx, instance)?;
    if runtime.class(ctx, "PATHNAME") != Some(class) {
        return if table.holds_constants {
            held_literal(ctx, table, word)
        } else {
            Err(FrontError::UnsupportedLiteral)
        };
    }
    let namestring = slot_ref(ctx, instance, 0)?;
    let namestring = word_characters(ctx, namestring)?;
    let identity = table.pathname_identity(ctx, word)?;
    Ok(Literal::SharedPathname {
        identity,
        namestring,
    })
}

/// Convert a number word into a [`NumberLiteral`].
///
/// # Errors
///
/// Returns [`FrontError::UnsupportedLiteral`] when the word is not a number
/// the literal set represents, and [`FrontError::Object`] for a malformed
/// number.
pub fn number_literal(ctx: &mut ThreadContext, word: Word) -> Result<NumberLiteral, FrontError> {
    match classify_form(ctx, word) {
        ObjectRef::Fixnum(value) => Ok(NumberLiteral::Fixnum(value)),
        ObjectRef::Bignum(_) => {
            let object = Bignum::from_word(word);
            Ok(NumberLiteral::Bignum {
                negative: bignum_sign(ctx, object)?,
                limbs: bignum_limbs(ctx, object)?,
            })
        }
        ObjectRef::Ratio(_) => {
            let object = Ratio::from_word(word);
            let numerator = ratio_numerator(ctx, object)?;
            let denominator = ratio_denominator(ctx, object)?;
            Ok(NumberLiteral::Ratio {
                numerator: Box::new(number_literal(ctx, numerator)?),
                denominator: Box::new(number_literal(ctx, denominator)?),
            })
        }
        ObjectRef::DoubleFloat(_) => Ok(NumberLiteral::DoubleFloat(double_value(
            ctx,
            DoubleFloat::from_word(word),
        )?)),
        ObjectRef::Complex(_) => {
            let object = Complex::from_word(word);
            let real = complex_real(ctx, object)?;
            let imaginary = complex_imag(ctx, object)?;
            Ok(NumberLiteral::Complex {
                real: Box::new(number_literal(ctx, real)?),
                imaginary: Box::new(number_literal(ctx, imaginary)?),
            })
        }
        _ => Err(FrontError::UnsupportedLiteral),
    }
}

/// Read every character of a string word.
fn word_characters(ctx: &ThreadContext, word: Word) -> Result<Vec<char>, FrontError> {
    let length = string_length(ctx, word)?;
    let mut characters = Vec::with_capacity(length);
    for index in 0..length {
        characters.push(string_ref(ctx, word, index)?);
    }
    Ok(characters)
}

/// Convert a heap symbol word. `nil` and `t` are immediate words, which
/// [`literal`] folds into their literals before it gets here.
fn symbol_literal(
    ctx: &mut ThreadContext,
    table: &mut UninternedTable,
    symbol: Word,
) -> Result<Literal, FrontError> {
    symbol_ref(ctx, table, symbol).map(Literal::Symbol)
}

/// Convert a cons word into a [`Literal::List`].
///
/// [`literal`] has refused circular conses, so the chain ends.
fn list_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let mut elements = Vec::new();
    let mut cursor = word;
    while cursor.is_cons() {
        let element = car(ctx, cursor)?;
        cursor = cdr(ctx, cursor)?;
        elements.push(convert(ctx, runtime, table, element)?);
    }
    let tail = convert(ctx, runtime, table, cursor)?;
    Ok(Literal::list(elements, tail))
}

/// Convert a simple-vector word into a [`Literal::Vector`].
fn vector_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let length = simple_vector_length(ctx, word)?;
    let mut elements = Vec::with_capacity(length);
    for index in 0..length {
        elements.push(convert(
            ctx,
            runtime,
            table,
            simple_vector_ref(ctx, word, index)?,
        )?);
    }
    Ok(Literal::Vector(elements))
}

/// Convert a general-array word into a [`Literal::Array`].
fn array_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let dimensions = array_dimensions(ctx, word)?;
    let element_type = array_element_type(ctx, word)?;
    let identity = table.object_identity(ctx, word)?;
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(FrontError::UnsupportedLiteral)?;
    let mut elements = Vec::with_capacity(total);
    for index in 0..total {
        elements.push(convert(
            ctx,
            runtime,
            table,
            array_row_major_ref(ctx, word, index)?,
        )?);
    }
    Ok(Literal::Array {
        identity,
        dimensions,
        element_type,
        elements,
    })
}

/// Refer to `word` itself rather than to a copy of it.
pub(crate) fn held_literal(
    ctx: &mut ThreadContext,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let identity = table.object_identity(ctx, word)?;
    Ok(Literal::Object { identity })
}

/// Convert a specialized-array word into a typed literal.
fn specialized_array_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let element_type = specialized_array_element_type(ctx, word)?;
    let dimensions = array_dimensions(ctx, word)?;
    // The object layer represents specialized arrays as rank-one arrays.
    // check-added-lines: allow(index) this object-layer invariant supplies dimensions[0].
    let length = dimensions[0];
    let identity = table.specialized_array_identity(ctx, word)?;
    let mut elements = Vec::with_capacity(length);
    for index in 0..length {
        elements.push(convert(
            ctx,
            runtime,
            table,
            array_row_major_ref(ctx, word, index)?,
        )?);
    }
    Ok(Literal::SpecializedArray {
        identity,
        element_type,
        elements,
    })
}
