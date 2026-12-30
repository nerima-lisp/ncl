//! `NCL-EXT::DEFINE-CONDITION-CLASS`/`NCL-EXT::CONDITION-SLOT-REF`, the two
//! Rust-builtin primitives `DEFINE-CONDITION` (in `ncl-lib-macros`) expands
//! onto (C1).
//!
//! `DEFINE-CONDITION-CLASS` allocates a class descriptor exactly like
//! [`crate::class::install_class`], but with two more slots: the
//! `:report` value (a string, which [`crate::condition_report`] reads, or a
//! function, which the printer gets from [`crate::report_function`] and
//! calls) and the `:default-initargs`. `CONDITION-SLOT-REF` is
//! `DEFINE-CONDITION`'s generated `:reader`/`:accessor` methods' only
//! primitive: it looks the slot up by name, because an inherited slot's
//! position differs from class to class.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, HeapRootedWords, Instance, LambdaList,
    MultipleValues, ObjectError, Parameter, ParameterType, Runtime, ThreadContext, Word, car, cdr,
    make_simple_vector, simple_vector_length, simple_vector_ref, simple_vector_set, slot_ref,
    string_length, string_ref, symbol_name,
};

use crate::class::{NAME_SLOT, direct_parents, superclass_of, wire_superclasses};
use crate::condition_builtins::is_condition;
use crate::list::proper_list;
use crate::slots::{DEFAULT_INITARGS_SLOT, REPORT_SLOT, SLOTS_SLOT};

/// The length of a descriptor `DEFINE-CONDITION` makes.
const DESCRIPTOR_LENGTH: usize = 5;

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

fn symbol_list_names(ctx: &ThreadContext, list: Word) -> Result<Vec<String>, ObjectError> {
    proper_list(ctx, list)?
        .into_iter()
        .map(|symbol| symbol_text(ctx, symbol))
        .collect()
}

/// Whether two lists of slot specs declare the same names in the same order.
fn same_slot_names(ctx: &ThreadContext, mut old: Word, mut new: Word) -> Result<bool, ObjectError> {
    while old != Word::NIL && new != Word::NIL {
        if car(ctx, car(ctx, old)?)? != car(ctx, car(ctx, new)?)? {
            return Ok(false);
        }
        old = cdr(ctx, old)?;
        new = cdr(ctx, new)?;
    }
    Ok(old == new)
}

/// The descriptor a redefinition of `name` rewrites: the one the same symbol
/// defined before with the same direct slots and parents. Instances hold their
/// slots by position, so any other redefinition needs a descriptor of its own.
fn redefinable_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    symbol: Word,
    parents: &[String],
    slots: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some(class) = runtime.class(ctx, name) else {
        return Ok(None);
    };
    if simple_vector_length(ctx, class).ok() != Some(DESCRIPTOR_LENGTH)
        || simple_vector_ref(ctx, class, NAME_SLOT)? != symbol
    {
        return Ok(None);
    }
    let old_parents = direct_parents(ctx, superclass_of(ctx, class)?)?;
    if old_parents.len() != parents.len() {
        return Ok(None);
    }
    for (old, parent) in old_parents.into_iter().zip(parents) {
        if runtime.class(ctx, parent) != Some(old) {
            return Ok(None);
        }
    }
    let old_slots = simple_vector_ref(ctx, class, SLOTS_SLOT)?;
    Ok(same_slot_names(ctx, old_slots, slots)?.then_some(class))
}

/// `(ncl-ext::define-condition-class name-symbol parent-symbols slot-specs
/// report default-initargs)`.
///
/// `parent-symbols` is a list of superclass name symbols (defaulting to
/// `(CONDITION)` when empty); `slot-specs` lists the direct slots and
/// `default-initargs` the defaults, both in the format [`crate::slots`]
/// documents; `report` is `NIL`, a string, or a function. A class cannot be its
/// own parent, which includes `CONDITION` with an empty list.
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
    let mut parent_names = symbol_list_names(ctx, argument(1)?)?;
    if parent_names.is_empty() {
        parent_names.push("CONDITION".to_owned());
    }
    if parent_names.contains(&name_text) {
        return Err(ObjectError::TypeError);
    }
    // Subclasses and instances hold the descriptor itself, and methods apply by
    // its identity, so redefining a condition rewrites it in place.
    let reused = redefinable_class(
        ctx,
        runtime,
        &name_text,
        argument(0)?,
        &parent_names,
        argument(2)?,
    )?;
    let descriptor = if let Some(class) = reused {
        HeapRootedWord::new(ctx, class)?
    } else {
        let value = make_simple_vector(
            ctx,
            runtime,
            &[argument(0)?, Word::NIL, Word::NIL, Word::NIL, Word::NIL],
        )?;
        HeapRootedWord::new(ctx, value)?
    };
    simple_vector_set(ctx, descriptor.get(), REPORT_SLOT, argument(3)?)?;
    simple_vector_set(ctx, descriptor.get(), SLOTS_SLOT, argument(2)?)?;
    simple_vector_set(ctx, descriptor.get(), DEFAULT_INITARGS_SLOT, argument(4)?)?;
    if reused.is_none() {
        runtime.define_class(ctx, name_text.clone(), descriptor.get())?;
    }

    let parent_refs: Vec<&str> = parent_names.iter().map(String::as_str).collect();
    wire_superclasses(ctx, runtime, &name_text, &parent_refs)?;

    argument(0)
}

/// `(ncl-ext::condition-slot-ref instance slot)`, where `slot` is a name or a
/// position. A position reads a value a Rust constructor stores without declaring a slot for it,
/// such as a `READER-ERROR` message. Only a condition has positions to read: a
/// restart's slots hold handler records.
fn condition_slot_ref_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (instance, slot) = (args.required(0)?, args.required(1)?);
    match slot.as_fixnum() {
        Some(position) if is_condition(ctx, instance) => slot_ref(
            ctx,
            Instance::from_word(instance),
            usize::try_from(position).map_err(|_| ObjectError::TypeError)?,
        ),
        Some(_) => Err(ObjectError::TypeError),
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
