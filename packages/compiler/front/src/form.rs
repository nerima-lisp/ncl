//! Reading `ncl-object` values as AST data.
//!
//! The reader produces `Word` values and the AST stores none, so these helpers
//! walk a form and convert it to [`Literal`] and [`SymbolRef`] values.

use std::collections::HashMap;

use ncl_arrays::{array_element_type, array_row_major_ref};
use ncl_object::{
    Bignum, Complex, DoubleFloat, Function, HeapRootedWord, Instance, ObjectError, ObjectRef,
    Package, Ratio, Runtime, ThreadContext, Word, array_dimensions, bignum_limbs, bignum_sign, car,
    cdr, classify, classify_object, complex_imag, complex_real, double_value, instance_class,
    ratio_denominator, ratio_numerator, simple_vector_length, simple_vector_ref, slot_ref,
    specialized_array_element_type, string_length, string_ref, symbol_name, symbol_package,
};

use crate::error::FrontError;
use crate::literal::{Literal, NumberLiteral};
use crate::symbols::SymbolRef;

/// Assigns expansion-local identities to symbols and arrays.
///
/// An uninterned symbol has no home package, so two of them with the same name
/// are distinct objects. Macroexpansion can collect while a form is converted,
/// so each keyed object is also registered as a root and the lookup maps are
/// rebuilt from the roots' current values after a collection. The maps are
/// rebuilt the same way as [`ncl_object::hash_table`]'s epoch check.
#[derive(Debug, Default)]
pub struct UninternedTable {
    epoch: u64,
    identities: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    arrays: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    specialized_arrays: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    pathnames: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    strings: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    identity_roots: Vec<RootedIdentity>,
    array_roots: Vec<RootedIdentity>,
    specialized_array_roots: Vec<RootedIdentity>,
    pathname_roots: Vec<RootedIdentity>,
    string_roots: Vec<RootedIdentity>,
    next: u32,
}

#[derive(Debug)]
struct RootedIdentity {
    identity: u32,
    word: HeapRootedWord,
}

impl UninternedTable {
    /// Create an empty table that follows `ctx`'s collection epoch.
    #[must_use]
    pub fn new(ctx: &mut ThreadContext) -> Self {
        Self {
            epoch: ctx.thread_access().heap_epoch(),
            ..Self::default()
        }
    }

    /// Return the identity of `symbol`, assigning one on first sight.
    ///
    /// # Errors
    /// Returns an object-layer error when the symbol cannot be rooted.
    pub fn identity(&mut self, ctx: &mut ThreadContext, symbol: Word) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.identities.get(&symbol) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, symbol)?;
        self.identity_roots.push(RootedIdentity { identity, word });
        self.identities.insert(symbol, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a general array.
    ///
    /// # Errors
    /// Returns an object-layer error when the array cannot be rooted.
    pub fn array_identity(
        &mut self,
        ctx: &mut ThreadContext,
        array: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.arrays.get(&array) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, array)?;
        self.array_roots.push(RootedIdentity { identity, word });
        self.arrays.insert(array, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a specialized array.
    ///
    /// # Errors
    /// Returns an object-layer error when the array cannot be rooted.
    pub fn specialized_array_identity(
        &mut self,
        ctx: &mut ThreadContext,
        array: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.specialized_arrays.get(&array) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, array)?;
        self.specialized_array_roots
            .push(RootedIdentity { identity, word });
        self.specialized_arrays.insert(array, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a string.
    ///
    /// # Errors
    /// Returns an object-layer error when the string cannot be rooted.
    fn string_identity(
        &mut self,
        ctx: &mut ThreadContext,
        string: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.strings.get(&string) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, string)?;
        self.string_roots.push(RootedIdentity { identity, word });
        self.strings.insert(string, identity);
        Ok(identity)
    }

    /// Rebuild the lookup maps from the rooted keys after a collection.
    fn refresh(&mut self, ctx: &mut ThreadContext) {
        let epoch = ctx.thread_access().heap_epoch();
        if self.epoch == epoch {
            return;
        }
        self.epoch = epoch;
        Self::rebuild(&mut self.identities, &self.identity_roots);
        Self::rebuild(&mut self.arrays, &self.array_roots);
        Self::rebuild(&mut self.specialized_arrays, &self.specialized_array_roots);
        Self::rebuild(&mut self.pathnames, &self.pathname_roots);
        Self::rebuild(&mut self.strings, &self.string_roots);
    }

    // check-added-lines: allow(word-table) The caller passes a map rebuilt from rooted keys.
    fn rebuild(lookup: &mut HashMap<Word, u32>, roots: &[RootedIdentity]) {
        lookup.clear();
        for rooted in roots {
            lookup.insert(rooted.word.get(), rooted.identity);
        }
    }

    const fn take_identity(next: &mut u32) -> u32 {
        let identity = *next;
        *next = next.wrapping_add(1);
        identity
    }
}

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
/// Returns [`FrontError::ImproperList`] when the list is dotted, and
/// [`FrontError::Object`] when the object layer rejects a cell.
pub fn list(ctx: &mut ThreadContext, word: Word) -> Result<Vec<Word>, FrontError> {
    let mut elements = Vec::new();
    let mut cursor = word;
    while cursor != Word::NIL {
        if !cursor.is_cons() {
            return Err(FrontError::ImproperList);
        }
        elements.push(car(ctx, cursor)?);
        cursor = cdr(ctx, cursor)?;
    }
    Ok(elements)
}

/// Convert a symbol word into a [`SymbolRef`].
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
    let package = symbol_package(ctx, word)?;
    if package == Word::NIL {
        let identity = table.identity(ctx, word)?;
        return Ok(SymbolRef::uninterned(name, identity));
    }
    let package = word_string(ctx, Package::from_word(package).name(ctx)?)?;
    Ok(SymbolRef::interned(package, name))
}

/// Convert a form word into a [`Literal`].
///
/// # Errors
///
/// Returns [`FrontError::UnsupportedLiteral`] for an object the frozen literal
/// set cannot represent, and [`FrontError::Object`] when the object layer
/// rejects a sub-object.
pub fn literal(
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
        ObjectRef::Cons(_) => cons_literal(ctx, runtime, table, word),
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
        ObjectRef::Array(_) => array_literal(ctx, runtime, table, word),
        ObjectRef::Function(_) | ObjectRef::Closure(_) => {
            global_function_name(ctx, table, word).map(Literal::GlobalFunction)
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
    let Some(class) = runtime.class(ctx, "PATHNAME") else {
        return Err(FrontError::UnsupportedLiteral);
    };
    let instance = Instance::from_word(word);
    if instance_class(ctx, instance)? != class {
        return Err(FrontError::UnsupportedLiteral);
    }
    let namestring = slot_ref(ctx, instance, 0)?;
    let namestring = word_characters(ctx, namestring)?;
    table.refresh(ctx);
    let identity = if let Some(identity) = table.pathnames.get(&word) {
        *identity
    } else {
        let identity = UninternedTable::take_identity(&mut table.next);
        let rooted = HeapRootedWord::new(ctx, word)?;
        table.pathname_roots.push(RootedIdentity {
            identity,
            word: rooted,
        });
        table.pathnames.insert(word, identity);
        identity
    };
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

/// Convert a symbol word, folding `nil` and `t` into their literals.
fn symbol_literal(
    ctx: &mut ThreadContext,
    table: &mut UninternedTable,
    symbol: Word,
) -> Result<Literal, FrontError> {
    let reference = symbol_ref(ctx, table, symbol)?;
    if reference.is_named("COMMON-LISP", "NIL") {
        return Ok(Literal::Nil);
    }
    if reference.is_named("COMMON-LISP", "T") {
        return Ok(Literal::T);
    }
    Ok(Literal::Symbol(reference))
}

/// Convert a cons word into a [`Literal::Cons`].
fn cons_literal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &mut UninternedTable,
    word: Word,
) -> Result<Literal, FrontError> {
    let head = car(ctx, word)?;
    let tail = cdr(ctx, word)?;
    let head = literal(ctx, runtime, table, head)?;
    let tail = literal(ctx, runtime, table, tail)?;
    Ok(Literal::Cons(Box::new(head), Box::new(tail)))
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
        elements.push(literal(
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
    let identity = table.array_identity(ctx, word)?;
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(FrontError::UnsupportedLiteral)?;
    let mut elements = Vec::with_capacity(total);
    for index in 0..total {
        elements.push(literal(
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
        elements.push(literal(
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
