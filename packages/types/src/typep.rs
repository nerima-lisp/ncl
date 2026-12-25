//! The `typep` predicate.

use ncl_object::{
    ArrayElementType, BuiltinFunctionCaller, Complex, FunctionArguments, FunctionCaller,
    FunctionDesignator, HeapRootedWord, Instance, MultipleValues, ObjectError, ObjectRef, Package,
    Runtime, ThreadContext, Word, array_dimensions, car, cdr, classify_object, complex_real, get,
    instance_class, layout, specialized_array_element_type, symbol_package,
};

use crate::adapter::from_word;
use crate::text::string_to_upper;
use crate::typeset::{Element, Leaf, TypeSet, bounds};
use crate::{NamedType, TypeError, TypeSpecifier, Value};

mod integer_range;
mod number_range;

use integer_range::typep_integer_range;

/// Test whether `object` satisfies the type specifier.
///
/// A `satisfies` specifier calls its predicate, so the call may collect.
///
/// # Errors
///
/// Returns [`TypeError::CannotInvoke`] for a `satisfies` specifier that holds
/// no predicate object and [`TypeError::UnexpandedDeftype`] for an unexpanded
/// `deftype`; propagates object-layer errors, including those of a predicate,
/// as [`TypeError::Object`].
pub fn typep(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    spec: &TypeSpecifier,
) -> Result<bool, TypeError> {
    match spec {
        TypeSpecifier::Named(named) => typep_named(ctx, runtime, object, *named),
        TypeSpecifier::IntegerRange { low, high } => typep_integer_range(ctx, object, *low, *high),
        TypeSpecifier::Or(specs) => any_match(ctx, runtime, object, specs),
        TypeSpecifier::And(specs) => all_match(ctx, runtime, object, specs),
        TypeSpecifier::Not(inner) => Ok(!typep(ctx, runtime, object, inner)?),
        TypeSpecifier::Member(items) => member_match(ctx, object, items),
        TypeSpecifier::Eql(item) => value_matches(ctx, object, item),
        TypeSpecifier::Satisfies(predicate) => call_predicate(ctx, runtime, object, predicate),
        TypeSpecifier::Array { .. } | TypeSpecifier::Vector { .. } => {
            array_in(ctx, object, &bounds(spec).upper)
        }
        TypeSpecifier::Complex(_) => complex_in(ctx, object, &bounds(spec).upper),
        TypeSpecifier::NumberRange { kind, low, high } => {
            number_range::typep_number_range(ctx, object, *kind, low, high)
        }
        TypeSpecifier::Cons { car, cdr } => typep_cons(ctx, runtime, object, car, cdr),
        TypeSpecifier::Function { .. } => Ok(is_function(ctx, object)),
        TypeSpecifier::Values(_) => Ok(true),
        TypeSpecifier::Deftype { name, .. } => Err(TypeError::UnexpandedDeftype(name.clone())),
        TypeSpecifier::Class(_) => Err(TypeError::InvalidForm),
    }
}

fn typep_named(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    named: NamedType,
) -> Result<bool, TypeError> {
    match named {
        NamedType::T | NamedType::ValuesType => Ok(true),
        NamedType::Nil | NamedType::ExtendedChar => Ok(false),
        NamedType::RandomState => is_instance_of(ctx, runtime, object, "RANDOM-STATE"),
        NamedType::Restart => is_instance_of(ctx, runtime, object, "RESTART"),
        NamedType::Character | NamedType::BaseChar => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::Character(_)
        )),
        NamedType::Bit => Ok(matches!(object.as_fixnum(), Some(0 | 1))),
        NamedType::StandardChar => Ok(
            matches!(classify_object(ctx, object), ObjectRef::Character(code) if is_standard_char(code)),
        ),
        NamedType::Boolean => Ok(object == Word::NIL || object == Word::TRUE),
        NamedType::Symbol => Ok(matches!(classify_object(ctx, object), ObjectRef::Symbol(_))),
        NamedType::Keyword => is_keyword(ctx, object),
        NamedType::Package => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::Package(_)
        )),
        NamedType::Cons => Ok(object.is_cons()),
        NamedType::List => Ok(object.is_list()),
        NamedType::Null => Ok(object == Word::NIL),
        NamedType::Atom => Ok(!object.is_cons()),
        NamedType::Function | NamedType::CompiledFunction => Ok(is_function(ctx, object)),
        NamedType::Number => Ok(is_number(ctx, object)),
        NamedType::Real => Ok(is_real(ctx, object)),
        NamedType::Rational => Ok(is_rational(ctx, object)),
        NamedType::Integer => {
            Ok(object.is_fixnum() || matches!(classify_object(ctx, object), ObjectRef::Bignum(_)))
        }
        NamedType::Fixnum => Ok(object.is_fixnum()),
        NamedType::Bignum => Ok(matches!(classify_object(ctx, object), ObjectRef::Bignum(_))),
        NamedType::Ratio => Ok(matches!(classify_object(ctx, object), ObjectRef::Ratio(_))),
        NamedType::Float
        | NamedType::ShortFloat
        | NamedType::SingleFloat
        | NamedType::DoubleFloat
        | NamedType::LongFloat => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::DoubleFloat(_)
        )),
        NamedType::Complex => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::Complex(_)
        )),
        NamedType::String
        | NamedType::BaseString
        | NamedType::SimpleString
        | NamedType::SimpleBaseString
        | NamedType::Vector
        | NamedType::SimpleVector
        | NamedType::Array
        | NamedType::SimpleArray
        | NamedType::BitVector
        | NamedType::SimpleBitVector => {
            array_in(ctx, object, &bounds(&TypeSpecifier::Named(named)).upper)
        }
        NamedType::Sequence => Ok(object.is_list()
            || array_in(
                ctx,
                object,
                &bounds(&TypeSpecifier::Named(NamedType::Vector)).upper,
            )?),
        NamedType::HashTable => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::HashTable(_)
        )),
        NamedType::Stream => Ok(matches!(classify_object(ctx, object), ObjectRef::Stream(_))),
        NamedType::Structure => Ok(matches!(
            classify_object(ctx, object),
            ObjectRef::Structure(_)
        )),
    }
}

fn call_predicate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    predicate: &Value,
) -> Result<bool, TypeError> {
    let symbol = match predicate {
        Value::Nil => Word::NIL,
        Value::True => Word::TRUE,
        Value::Object { root, .. } => root.get(),
        Value::Integer(_)
        | Value::Character(_)
        | Value::String(_)
        | Value::Symbol(_)
        | Value::Keyword(_)
        | Value::Float(_)
        | Value::Ratio { .. }
        | Value::Opaque(_) => return Err(TypeError::CannotInvoke(predicate.clone())),
    };
    FunctionDesignator::try_from_word(ctx, symbol)
        .and_then(|designator| {
            BuiltinFunctionCaller.call_function(
                ctx,
                runtime,
                designator,
                FunctionArguments::new(&[object]),
                &mut MultipleValues::default(),
            )
        })
        .map(|result| result != Word::NIL)
        .map_err(TypeError::from)
}

fn any_match(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    specs: &[TypeSpecifier],
) -> Result<bool, TypeError> {
    let object = HeapRootedWord::new(ctx, object)?;
    for spec in specs {
        if typep(ctx, runtime, object.get(), spec)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn all_match(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    specs: &[TypeSpecifier],
) -> Result<bool, TypeError> {
    let object = HeapRootedWord::new(ctx, object)?;
    for spec in specs {
        if !typep(ctx, runtime, object.get(), spec)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn member_match(ctx: &ThreadContext, object: Word, items: &[Value]) -> Result<bool, TypeError> {
    for item in items {
        if value_matches(ctx, object, item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[expect(
    clippy::similar_names,
    reason = "A cons type checks its car and cdr against separate type specifiers."
)]
fn typep_cons(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    car_spec: &TypeSpecifier,
    cdr_spec: &TypeSpecifier,
) -> Result<bool, TypeError> {
    if !object.is_cons() {
        return Ok(false);
    }
    let object = HeapRootedWord::new(ctx, object)?;
    let car_object = car(ctx, object.get())?;
    if !typep(ctx, runtime, car_object, car_spec)? {
        return Ok(false);
    }
    let cdr_object = cdr(ctx, object.get())?;
    typep(ctx, runtime, cdr_object, cdr_spec)
}

/// Whether `object` is a complex number that `set` contains.
fn complex_in(ctx: &ThreadContext, object: Word, set: &TypeSet) -> Result<bool, TypeError> {
    let ObjectRef::Complex(word) = classify_object(ctx, object) else {
        return Ok(false);
    };
    let real = complex_real(ctx, Complex::from_word(word))?;
    Ok(set.holds(
        if matches!(classify_object(ctx, real), ObjectRef::DoubleFloat(_)) {
            Leaf::ComplexFloat
        } else {
            Leaf::ComplexRational
        },
    ))
}

/// Whether `object` is an array that `set` contains.
fn array_in(ctx: &ThreadContext, object: Word, set: &TypeSet) -> Result<bool, TypeError> {
    let Some((element, simple)) = array_element(ctx, object)? else {
        return Ok(false);
    };
    Ok(set
        .array_shapes(element, simple)
        .contains(&array_dimensions(ctx, object)?))
}

/// The element type and simplicity of an array, or `None` for other objects.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Non-array object kinds are in no array type."
)]
pub(crate) fn array_element(
    ctx: &ThreadContext,
    object: Word,
) -> Result<Option<(Element, bool)>, ObjectError> {
    Ok(Some(match classify_object(ctx, object) {
        ObjectRef::SimpleVector(_) => (Element::T, true),
        ObjectRef::String(_) => (Element::Character, true),
        ObjectRef::SpecializedArray(word) => {
            (element_of(specialized_array_element_type(ctx, word)?), true)
        }
        ObjectRef::Array(word) => {
            let tag = get(
                ctx,
                word,
                layout::widetag::NON_SIMPLE_ARRAY,
                layout::array_offset::ELEMENT_TYPE,
            )?;
            (
                element_of(ArrayElementType::from_word(tag)?),
                ncl_arrays::simple_array_p(ctx, word)?,
            )
        }
        _ => return Ok(None), // check-added-lines: allow(wildcard) other kinds are no array
    }))
}

const fn element_of(element: ArrayElementType) -> Element {
    match element {
        ArrayElementType::T => Element::T,
        ArrayElementType::Nil => Element::Nil,
        ArrayElementType::Bit => Element::Bit,
        ArrayElementType::Character | ArrayElementType::BaseChar => Element::Character,
        ArrayElementType::Fixnum => Element::Fixnum,
        ArrayElementType::Signed => Element::Signed,
        ArrayElementType::Unsigned => Element::Unsigned,
        ArrayElementType::SingleFloat | ArrayElementType::DoubleFloat => Element::Float,
    }
}

fn is_instance_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    name: &str,
) -> Result<bool, TypeError> {
    if !matches!(classify_object(ctx, object), ObjectRef::Instance(_)) {
        return Ok(false);
    }
    let class = instance_class(ctx, Instance::from_word(object))?;
    Ok(runtime.class(ctx, name) == Some(class))
}

#[must_use]
fn is_function(ctx: &ThreadContext, object: Word) -> bool {
    matches!(
        classify_object(ctx, object),
        ObjectRef::Function(_) | ObjectRef::Closure(_)
    )
}

#[must_use]
fn is_number(ctx: &ThreadContext, object: Word) -> bool {
    object.is_fixnum()
        || matches!(
            classify_object(ctx, object),
            ObjectRef::Bignum(_)
                | ObjectRef::Ratio(_)
                | ObjectRef::DoubleFloat(_)
                | ObjectRef::Complex(_)
        )
}

#[must_use]
fn is_real(ctx: &ThreadContext, object: Word) -> bool {
    object.is_fixnum()
        || matches!(
            classify_object(ctx, object),
            ObjectRef::Bignum(_) | ObjectRef::Ratio(_) | ObjectRef::DoubleFloat(_)
        )
}

#[must_use]
fn is_rational(ctx: &ThreadContext, object: Word) -> bool {
    object.is_fixnum()
        || matches!(
            classify_object(ctx, object),
            ObjectRef::Bignum(_) | ObjectRef::Ratio(_)
        )
}

/// CLHS 2.1.3: a standard character is a graphic ASCII character or newline.
pub(crate) const fn is_standard_char(code: u32) -> bool {
    matches!(code, 10 | 32..=126)
}

pub(crate) fn is_keyword(ctx: &ThreadContext, object: Word) -> Result<bool, TypeError> {
    if object == Word::NIL || !matches!(classify_object(ctx, object), ObjectRef::Symbol(_)) {
        return Ok(false);
    }
    let package = symbol_package(ctx, object)?;
    if package == Word::NIL {
        return Ok(false);
    }
    let name = Package::from_word(package).name(ctx)?;
    Ok(string_to_upper(ctx, name)? == "KEYWORD")
}

fn value_matches(ctx: &ThreadContext, object: Word, value: &Value) -> Result<bool, TypeError> {
    let identical = match value {
        Value::Object { root, .. } => ncl_object::eql(ctx, root.get(), object),
        Value::Opaque(bits) => Ok(*bits == object.bits()),
        Value::Nil
        | Value::True
        | Value::Integer(_)
        | Value::Character(_)
        | Value::String(_)
        | Value::Symbol(_)
        | Value::Keyword(_)
        | Value::Float(_)
        | Value::Ratio { .. } => Ok(false),
    };
    identical.map_err(TypeError::from).and_then(|identical| {
        if identical {
            Ok(true)
        } else {
            from_word(ctx, object).map(|converted| converted == *value)
        }
    })
}
