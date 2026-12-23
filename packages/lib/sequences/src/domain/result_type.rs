//! Result type specifiers accepted by MAP and CONCATENATE.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, HeapRootedWord, LispError, Local, ObjectError, ObjectRef, Package, Runtime,
    Scope, ThreadContext, Word, classify_object, string_length, string_ref, symbol_name,
};
use ncl_types::NamedType;

/// The length a vector type requires.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VectorLength {
    Any,
    Exactly(usize),
}

/// The sequence representation named by a result type specifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResultType {
    List,
    Cons,
    Null,
    Vector {
        element_type: ArrayElementType,
        length: VectorLength,
    },
}

impl ResultType {
    /// Resolve a type specifier after expanding its `deftype` names.
    ///
    /// # Errors
    /// Signals a type error when the specifier does not name a list or a
    /// rank-one array type.
    pub fn resolve(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        specifier: Word,
    ) -> Result<Self, ObjectError> {
        let mut scope = Scope::new(ctx);
        let expanded =
            ncl_types::expand_deftype_specifier(scope.context_mut(), runtime, specifier)?;
        let expanded = scope.root::<Word>(Local::from_word(expanded));
        let specifier = scope.get(expanded).as_word();
        if let Some(result) = parse(scope.context_mut(), runtime, specifier)? {
            return Ok(result);
        }
        let specifier = scope.get(expanded).as_word();
        let datum = if specifier.is_cons() {
            ncl_object::car(scope.context(), specifier)?
        } else {
            specifier
        };
        type_error(scope.context_mut(), runtime, datum, "SEQUENCE", None)
    }

    /// Build the result sequence from its elements.
    ///
    /// # Errors
    /// Signals a type error when the number of elements or an element does not
    /// fit the result type.
    pub fn build(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        values: &[Word],
    ) -> Result<Word, ObjectError> {
        match self {
            Self::List => super::list_from(ctx, runtime, values),
            Self::Cons if values.is_empty() => type_error(ctx, runtime, Word::NIL, "CONS", None),
            Self::Cons => super::list_from(ctx, runtime, values),
            Self::Null if values.is_empty() => Ok(Word::NIL),
            Self::Null => {
                let list = super::list_from(ctx, runtime, values)?;
                type_error(ctx, runtime, list, "NULL", None)
            }
            Self::Vector {
                length: VectorLength::Exactly(length),
                ..
            } if length != values.len() => {
                let actual = length_word(values.len())?;
                type_error(ctx, runtime, actual, "EQL", Some(length_word(length)?))
            }
            Self::Vector { element_type, .. } => {
                super::vector_from(ctx, runtime, element_type, values)
            }
        }
    }
}

fn length_word(length: usize) -> Result<Word, ObjectError> {
    i64::try_from(length)
        .map(Word::fixnum)
        .map_err(|_| ObjectError::Layout)
}

/// Signal a type error whose expected type is `name`, or `(name argument)`.
fn type_error<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    name: &str,
    argument: Option<Word>,
) -> Result<T, ObjectError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let symbol = Package::from_word(package).intern(ctx, runtime, name)?.0;
    let expected_type = match argument {
        Some(argument) => super::list_from(ctx, runtime, &[symbol, argument])?,
        None => symbol,
    };
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Err(ObjectError::TypeError)
}

fn symbol_text(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(None);
    };
    let name = symbol_name(ctx, symbol)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}

/// Split a type specifier into its name and operands.
fn type_form(
    ctx: &ThreadContext,
    specifier: Word,
) -> Result<Option<(String, Vec<Word>)>, ObjectError> {
    if !specifier.is_cons() {
        return Ok(symbol_text(ctx, specifier)?.map(|name| (name, Vec::new())));
    }
    let Some(name) = symbol_text(ctx, ncl_object::car(ctx, specifier)?)? else {
        return Ok(None);
    };
    let operands = super::sequence_value(ctx, ncl_object::cdr(ctx, specifier)?)
        .and_then(|operands| super::selection::sequence_values(ctx, operands))?;
    Ok(Some((name, operands)))
}

fn parse(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Option<ResultType>, ObjectError> {
    let Some((name, operands)) = type_form(ctx, specifier)? else {
        return Ok(None);
    };
    match (name.as_str(), operands.as_slice()) {
        ("LIST", []) => Ok(Some(ResultType::List)),
        ("CONS", []) => Ok(Some(ResultType::Cons)),
        ("NULL", []) => Ok(Some(ResultType::Null)),
        ("SIMPLE-VECTOR", size) => sized_vector(ctx, ArrayElementType::T, size),
        ("STRING" | "SIMPLE-STRING" | "BASE-STRING" | "SIMPLE-BASE-STRING", size) => {
            sized_vector(ctx, ArrayElementType::Character, size)
        }
        ("BIT-VECTOR" | "SIMPLE-BIT-VECTOR", size) => {
            sized_vector(ctx, ArrayElementType::Bit, size)
        }
        ("VECTOR", []) => sized_vector(ctx, ArrayElementType::T, &[]),
        ("VECTOR", [element, size @ ..]) => element_vector(ctx, runtime, *element, size),
        ("ARRAY" | "SIMPLE-ARRAY", [element, dimensions]) => {
            if dimensions.as_fixnum() == Some(1) {
                return element_vector(ctx, runtime, *element, &[]);
            }
            if !dimensions.is_cons() {
                return Ok(None);
            }
            let dimensions = super::sequence_value(ctx, *dimensions)
                .and_then(|dimensions| super::selection::sequence_values(ctx, dimensions))?;
            match dimensions.as_slice() {
                [_] => element_vector(ctx, runtime, *element, &dimensions),
                _ => Ok(None), // check-added-lines: allow(wildcard) sequences are rank-one arrays
            }
        }
        _ => Ok(None), // check-added-lines: allow(wildcard) every other type is not a sequence type
    }
}

fn element_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element: Word,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    let Some(length) = vector_length(ctx, size)? else {
        return Ok(None);
    };
    Ok(
        element_type(ctx, runtime, element)?.map(|element_type| ResultType::Vector {
            element_type,
            length,
        }),
    )
}

fn sized_vector(
    ctx: &ThreadContext,
    element_type: ArrayElementType,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    Ok(vector_length(ctx, size)?.map(|length| ResultType::Vector {
        element_type,
        length,
    }))
}

/// Read an optional size operand, or return `None` when it is invalid.
fn vector_length(ctx: &ThreadContext, size: &[Word]) -> Result<Option<VectorLength>, ObjectError> {
    Ok(match size {
        [] => Some(VectorLength::Any),
        [size] => match size.as_fixnum() {
            Some(size) => usize::try_from(size).ok().map(VectorLength::Exactly),
            None => (symbol_text(ctx, *size)?.as_deref() == Some("*")).then_some(VectorLength::Any),
        },
        _ => None, // check-added-lines: allow(wildcard) vector types take at most one size
    })
}

/// Upgrade an element type specifier, or return `None` when it names no type.
fn element_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Option<ArrayElementType>, ObjectError> {
    if specifier == Word::NIL || specifier == Word::TRUE {
        return Ok(Some(ArrayElementType::T));
    }
    let Some((name, operands)) = type_form(ctx, specifier)? else {
        return Ok(None);
    };
    let first = operands.first().and_then(|operand| operand.as_fixnum());
    Ok(match name.as_str() {
        "BIT" => Some(ArrayElementType::Bit),
        "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR" => {
            Some(ArrayElementType::Character)
        }
        "FIXNUM" => Some(ArrayElementType::Fixnum),
        "MOD" if matches!(first, Some(1 | 2)) => Some(ArrayElementType::Bit),
        "UNSIGNED-BYTE" | "MOD" => Some(ArrayElementType::Unsigned),
        "INTEGER" if first.is_some_and(|low| low >= 0) => Some(ArrayElementType::Unsigned),
        "INTEGER" | "SIGNED-BYTE" => Some(ArrayElementType::Signed),
        "FLOAT" | "SHORT-FLOAT" | "SINGLE-FLOAT" => Some(ArrayElementType::SingleFloat),
        "DOUBLE-FLOAT" | "LONG-FLOAT" => Some(ArrayElementType::DoubleFloat),
        "*" | "OR" | "AND" | "NOT" | "MEMBER" | "EQL" | "SATISFIES" => Some(ArrayElementType::T),
        name => (NamedType::from_name(name).is_some() || runtime.class(ctx, name).is_some())
            .then_some(ArrayElementType::T),
    })
}
