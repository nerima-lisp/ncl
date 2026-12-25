//! The single object-layer adapter for type-specifier values.

use std::rc::Rc;

use ncl_object::{
    DoubleFloat, HeapRootedWord, ObjectRef, Ratio, ThreadContext, Word, classify_object,
    double_value, make_ratio, ratio_denominator, ratio_numerator, string_length, string_ref,
    symbol_name,
};

use crate::text::string_to_upper;
use crate::{ObjectKind, TypeError, Value};

/// Convert a runtime word to the value-object representation used by the
/// domain. Unsupported heap values retain their stable serialized identity.
pub(crate) fn from_word(ctx: &ThreadContext, word: Word) -> Result<Value, TypeError> {
    if word == Word::NIL {
        return Ok(Value::Nil);
    }
    if word == Word::TRUE {
        return Ok(Value::True);
    }
    if let Some(value) = word.as_fixnum() {
        return Ok(Value::Integer(value));
    }
    if let Some(value) = word.as_character() {
        return Ok(Value::Character(value));
    }
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Unsupported heap objects retain their stable identity as opaque values."
    )]
    match classify_object(ctx, word) {
        ObjectRef::Symbol(_) => {
            let name = string_to_upper(ctx, symbol_name(ctx, word)?)?;
            Ok(if crate::typep::is_keyword(ctx, word)? {
                Value::Keyword(name)
            } else {
                Value::Symbol(name)
            })
        }
        ObjectRef::DoubleFloat(_) => Ok(Value::Float(
            double_value(ctx, DoubleFloat::from_word(word))?.to_bits(),
        )),
        ObjectRef::Ratio(_) => {
            let ratio = Ratio::from_word(word);
            Ok(
                match (
                    ratio_numerator(ctx, ratio)?.as_fixnum(),
                    ratio_denominator(ctx, ratio)?.as_fixnum(),
                ) {
                    (Some(numerator), Some(denominator)) => Value::Ratio {
                        numerator,
                        denominator,
                    },
                    (None, _) | (_, None) => Value::Opaque(word.bits()),
                },
            )
        }
        ObjectRef::String(_) => {
            let length = string_length(ctx, word)?;
            let mut value = String::with_capacity(length);
            for index in 0..length {
                value.push(string_ref(ctx, word, index)?);
            }
            Ok(Value::String(value))
        }
        _ => Ok(Value::Opaque(word.bits())),
    }
}

/// A heap object registered as a root, so that reading it after a collection
/// gives its current address.
#[derive(Clone, Debug)]
pub struct ObjectRoot(Rc<HeapRootedWord>);

impl ObjectRoot {
    /// The object's current word.
    #[must_use]
    pub fn get(&self) -> Word {
        self.0.get()
    }
}

impl PartialEq for ObjectRoot {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl Eq for ObjectRoot {}

/// Convert a `member` or `eql` operand, keeping the identity of a heap object
/// across the allocations that the rest of the parse makes.
pub(crate) fn operand_value(ctx: &ThreadContext, word: Word) -> Result<Value, TypeError> {
    let kind = match from_word(ctx, word)? {
        Value::Symbol(_) => ObjectKind::Symbol,
        Value::Keyword(_) => ObjectKind::Keyword,
        Value::Opaque(_) => ObjectKind::Other,
        scalar @ (Value::Nil
        | Value::True
        | Value::Integer(_)
        | Value::Character(_)
        | Value::String(_)
        | Value::Float(_)
        | Value::Ratio { .. }
        | Value::Object { .. }) => return Ok(scalar),
    };
    Ok(Value::Object {
        root: ObjectRoot(Rc::new(HeapRootedWord::new(ctx, word)?)),
        kind,
    })
}

/// Convert a value object back to a runtime word.
///
/// The runtime and package are required for allocating strings and symbols;
/// opaque values are intentionally rejected instead of being reconstructed
/// through an unchecked cast.
pub fn serialize_value(
    ctx: &mut ThreadContext,
    runtime: &ncl_object::Runtime,
    value: &Value,
) -> Result<Word, TypeError> {
    match value {
        Value::Nil => Ok(Word::NIL),
        Value::True => Ok(Word::TRUE),
        Value::Integer(value) => Ok(Word::fixnum(*value)),
        Value::Character(value) => Ok(Word::character(*value)),
        Value::String(value) => Ok(ncl_object::make_string(
            ctx,
            runtime,
            &value.chars().collect::<Vec<_>>(),
        )?),
        Value::Float(bits) => {
            Ok(ncl_object::make_double(ctx, runtime, f64::from_bits(*bits))?.into())
        }
        Value::Ratio {
            numerator,
            denominator,
        } => Ok(make_ratio(
            ctx,
            runtime,
            Word::fixnum(*numerator),
            Word::fixnum(*denominator),
        )?
        .into()),
        Value::Symbol(name) | Value::Keyword(name) => {
            let package_name = if matches!(value, Value::Keyword(_)) {
                "KEYWORD"
            } else {
                "COMMON-LISP"
            };
            let package = runtime
                .find_package(ctx, package_name)
                .ok_or(ncl_object::ObjectError::PackageConflict)?;
            Ok(ncl_object::Package::from_word(package)
                .intern(ctx, runtime, name)?
                .0)
        }
        Value::Object { .. } | Value::Opaque(_) => Err(TypeError::CannotSerialize),
    }
}
