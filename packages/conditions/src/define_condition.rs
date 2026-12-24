//! `NCL-EXT::DEFINE-CONDITION-CLASS`/`NCL-EXT::CONDITION-SLOT-REF`, the two
//! Rust-builtin primitives `DEFINE-CONDITION` (in `ncl-lib-macros`) expands
//! onto (C1).
//!
//! `DEFINE-CONDITION-CLASS` allocates a class descriptor exactly like
//! [`crate::class::install_class`], but with two more slots: the
//! `:report` value (a string, read directly by
//! [`crate::register::condition_report`]; a function is accepted and stored
//! but not invoked by the default reporting path (see that function's
//! doc) and the `:default-initargs`. `CONDITION-SLOT-REF` is
//! `DEFINE-CONDITION`'s generated `:reader`/`:accessor` functions' only
//! primitive: it looks the slot up by name, because an inherited slot's
//! position differs from class to class.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, HeapRootedWords, Instance, LambdaList,
    MultipleValues, ObjectError, Parameter, ParameterType, Runtime, ThreadContext, Word, car, cdr,
    make_simple_vector, make_string, simple_vector_ref, simple_vector_set, slot_ref, string_length, string_ref,
    symbol_name,
};

use crate::class::{NAME_SLOT, wire_superclasses};
use crate::slots::{DEFAULT_INITARGS_SLOT, SLOTS_SLOT};

const ANY: Parameter = Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
};

fn symbol_text(ctx: &ThreadContext, symbol: Word) -> Result<String, ObjectError> {
    let name = symbol_name(ctx, symbol)?;
    let length = string_length(ctx, name)?;
    let mut text = String::with_capacity(length);
    for index in 0..length {
        text.push(string_ref(ctx, name, index)?);
    }
    Ok(text)
}

fn symbol_list_names(ctx: &ThreadContext, mut list: Word) -> Result<Vec<String>, ObjectError> {
    let mut names = Vec::new();
    while list != Word::NIL {
        names.push(symbol_text(ctx, car(ctx, list)?)?);
        list = cdr(ctx, list)?;
    }
    Ok(names)
}

/// `(ncl-ext::define-condition-class name-symbol parent-symbols slot-specs
/// report default-initargs)`.
///
/// `parent-symbols` is a list of superclass name symbols (defaulting to
/// `(CONDITION)` when empty); `slot-specs` lists the direct slots and
/// `default-initargs` the defaults, both in the format [`crate::slots`]
/// documents; `report` is `NIL`, a string, or a function.
fn define_condition_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let arguments = HeapRootedWords::new(
        ctx,
        &[
            args.required(0)?,
            args.required(1)?,
            args.required(2)?,
            args.required(3)?,
            args.required(4)?,
        ],
    )?;
    let argument = |index: usize| {
        arguments
            .get(index)
            .map(HeapRootedWord::get)
            .ok_or(ObjectError::Layout)
    };

    let name_text = symbol_text(ctx, argument(0)?)?;
    let name_word_value = make_string(ctx, runtime, &name_text.chars().collect::<Vec<_>>())?;
    let name_word = HeapRootedWord::new(ctx, name_word_value)?;
    let descriptor_value = make_simple_vector(
        ctx,
        runtime,
        &[
            name_word.get(),
            Word::NIL,
            Word::NIL,
            argument(3)?,
            Word::NIL,
        ],
    )?;
    let descriptor = HeapRootedWord::new(ctx, descriptor_value)?;
    simple_vector_set(ctx, descriptor.get(), SLOTS_SLOT, argument(2)?)?;
    simple_vector_set(ctx, descriptor.get(), DEFAULT_INITARGS_SLOT, argument(4)?)?;
    runtime.define_class(ctx, name_text.clone(), descriptor.get())?;

    let mut parent_names = symbol_list_names(ctx, argument(1)?)?;
    if parent_names.is_empty() {
        parent_names.push("CONDITION".to_owned());
    }
    let parent_refs: Vec<&str> = parent_names.iter().map(String::as_str).collect();
    wire_superclasses(ctx, runtime, &name_text, &parent_refs)?;

    argument(0)
}

/// `(ncl-ext::condition-slot-ref instance slot)`, where `slot` is a name, a list
/// of `(class-name . slot-name)`, or a position. A position
/// reads a value a Rust constructor stores without declaring a slot for it,
/// such as a `READER-ERROR` message.
fn condition_slot_ref_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (instance, slot) = (args.required(0)?, args.required(1)?);
    match slot.as_fixnum() {
        Some(position) => slot_ref(
            ctx,
            Instance::from_word(instance),
            usize::try_from(position).map_err(|_| ObjectError::TypeError)?,
        ),
        None if slot.is_cons() => reader_slot(ctx, instance, slot),
        None => crate::slots::named_slot(ctx, instance, slot),
    }
}


/// Register `NCL-EXT::DEFINE-CONDITION-CLASS` and `NCL-EXT::CONDITION-SLOT-REF`.
///
/// # Errors
/// Returns an object-layer error when registration fails.
pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let five = Builtin {
        lambda_list: LambdaList::fixed(&[ANY, ANY, ANY, ANY, ANY]),
        convention: BuiltinConvention::Direct(Arity::exact(5)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::NclExt,
            BuiltinName::new("DEFINE-CONDITION-CLASS"),
        ),
        BuiltinImplementation::direct(five, define_condition_class_builtin),
    )?;
    let two = Builtin {
        lambda_list: LambdaList::fixed(&[ANY, ANY]),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::NclExt,
            BuiltinName::new("CONDITION-SLOT-REF"),
        ),
        BuiltinImplementation::direct(two, condition_slot_ref_builtin),
    )?;
    Ok(())
}
/// Read the slot that `readers`, a list of `(class-name . slot-name)` newest
/// first, declares for the most specific class of `instance` it names.
fn reader_slot(ctx: &ThreadContext, instance: Word, readers: Word) -> Result<Word, ObjectError> {
    let class = crate::condition_class_of(ctx, instance)
        .map_err(|_| ObjectError::TypeError)?
        .as_word();
    let mut precedence = Vec::new();
    crate::slots::general_first(ctx, class, &mut precedence)?;
    for class in precedence.into_iter().rev() {
        let class_name = simple_vector_ref(ctx, class, NAME_SLOT)?;
        let mut rest = readers;
        while rest != Word::NIL {
            let entry = car(ctx, rest)?;
            if string_words_equal(ctx, class_name, symbol_name(ctx, car(ctx, entry)?)?)? {
                return crate::slots::named_slot(ctx, instance, cdr(ctx, entry)?);
            }
            rest = cdr(ctx, rest)?;
        }
    }
    Err(ObjectError::TypeError)
}

fn string_words_equal(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    let length = string_length(ctx, left)?;
    if length != string_length(ctx, right)? {
        return Ok(false);
    }
    for index in 0..length {
        if string_ref(ctx, left, index)? != string_ref(ctx, right, index)? {
            return Ok(false);
        }
    }
    Ok(true)
}
