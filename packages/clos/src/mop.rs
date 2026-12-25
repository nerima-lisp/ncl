//! NCL-MOP callbacks for the object-backed CLOS descriptors.
//!
//! This module is deliberately separate from registration.  The runtime owner
//! can expose [`builtin_descriptors`] from its registration pass without
//! changing the descriptor representation used by `ncl-clos` today.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinImplementation, BuiltinName, BuiltinPackage, Fixnum,
    HandleVec, Instance, LambdaList, Local, MultipleValues, ObjectError, ObjectRef, Runtime, Scope,
    ThreadContext, Word, car, classify_object, instance_class, simple_vector_length,
    simple_vector_ref, slot_ref,
};

const ARG: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ARG"),
    ty: ncl_object::ParameterType::Any,
};
const A1: &[ncl_object::Parameter] = &[ARG];
const A3: &[ncl_object::Parameter] = &[ARG, ARG, ARG];

const fn fixed(required: &'static [ncl_object::Parameter], arity: Arity) -> Builtin {
    Builtin {
        lambda_list: LambdaList::fixed(required),
        convention: ncl_object::BuiltinConvention::Direct(arity),
    }
}

/// A registration-ready MOP callback descriptor.
#[derive(Clone, Copy, Debug)]
pub struct MopBuiltinDescriptor {
    /// Package containing the function name.
    pub package: BuiltinPackage,
    /// External Lisp name.
    pub name: BuiltinName,
    /// Typed argument and calling convention metadata.
    pub builtin: Builtin,
    /// Safe Rust callback used by `Runtime::register_builtin`.
    pub callback: ncl_object::RustBuiltin,
}

/// Return the MOP callbacks owned by this module.
#[must_use]
pub const fn builtin_descriptors() -> &'static [MopBuiltinDescriptor] {
    &BUILTINS
}

const BUILTINS: [MopBuiltinDescriptor; 12] = [
    descriptor(
        "CLASS-PRECEDENCE-LIST",
        fixed(A1, Arity::exact(1)),
        class_precedence_list_builtin,
    ),
    descriptor(
        "CLASS-SLOTS",
        fixed(A1, Arity::exact(1)),
        class_slots_builtin,
    ),
    descriptor(
        "CLASS-DIRECT-SLOTS",
        fixed(A1, Arity::exact(1)),
        class_direct_slots_builtin,
    ),
    descriptor(
        "CLASS-DIRECT-SUPERCLASSES",
        fixed(A1, Arity::exact(1)),
        class_direct_superclasses_builtin,
    ),
    descriptor(
        "CLASS-FINALIZED-P",
        fixed(A1, Arity::exact(1)),
        class_finalized_p_builtin,
    ),
    descriptor(
        "SLOT-DEFINITION-NAME",
        fixed(A1, Arity::exact(1)),
        slot_definition_name_builtin,
    ),
    descriptor(
        "SLOT-DEFINITION-LOCATION",
        fixed(A1, Arity::exact(1)),
        slot_definition_location_builtin,
    ),
    descriptor(
        "SLOT-VALUE-USING-CLASS",
        fixed(A3, Arity::exact(3)),
        slot_value_using_class_builtin,
    ),
    descriptor(
        "SLOT-BOUNDP-USING-CLASS",
        fixed(A3, Arity::exact(3)),
        slot_boundp_using_class_builtin,
    ),
    descriptor(
        "SLOT-MAKUNBOUND-USING-CLASS",
        fixed(A3, Arity::exact(3)),
        slot_makunbound_using_class_builtin,
    ),
    descriptor(
        "EQL-SPECIALIZER-OBJECT",
        fixed(A1, Arity::exact(1)),
        eql_specializer_object_builtin,
    ),
    descriptor(
        "METHOD-QUALIFIERS",
        fixed(A1, Arity::exact(1)),
        method_qualifiers_builtin,
    ),
];

pub(super) fn method_qualifiers_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let method_word = args.required(0)?;
    // A method object holds its registry entry in slot 0; method combination
    // forms pass the entry itself.
    let entry_word = match classify_object(scope.context(), method_word) {
        ObjectRef::Instance(_) => slot_ref(scope.context(), Instance::from_word(method_word), 0)?,
        _ => method_word, // check-added-lines: allow(wildcard) every other object is read as an entry
    };
    let entry: ncl_object::Handle<'_, Word> = scope.root(Local::from_word(entry_word));
    let fields = scope.list_to_handle_vec(Local::from_word(scope.get(entry).as_word()))?;
    let [_, _, _, _, qualifiers, ..] = fields.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    Ok(scope.get(*qualifiers).as_word())
}

const fn descriptor(
    name: &'static str,
    builtin: Builtin,
    callback: ncl_object::RustBuiltin,
) -> MopBuiltinDescriptor {
    MopBuiltinDescriptor {
        package: BuiltinPackage::NclMop,
        name: BuiltinName::new(name),
        builtin,
        callback,
    }
}

/// Class descriptor field containing its name.
pub const CLASS_NAME: usize = 0;
/// Class descriptor field containing its direct superclass descriptor.
pub const CLASS_DIRECT_SUPERCLASS: usize = 1;
/// Class descriptor field containing its effective slot descriptor vector.
pub const CLASS_SLOTS: usize = 2;
/// Class descriptor field containing effective slot metadata.
pub const CLASS_EFFECTIVE_SLOTS: usize = 4;
/// Slot descriptor field containing its name.
pub const SLOT_NAME: usize = 0;
/// Slot descriptor field containing its finalized instance location.
pub const SLOT_LOCATION: usize = 1;
/// EQL-specializer field containing the specialized object.
pub const EQL_SPECIALIZER_OBJECT: usize = 1;

/// Make a slot descriptor understood by the callbacks in this module.
///
/// # Errors
/// Returns an object error when the descriptor allocation fails.
pub fn make_slot_descriptor(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    location: Option<Fixnum>,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let values = scope.root_many(&[
        Local::from_word(name),
        Local::from_word(location.map_or(Word::NIL, Fixnum::as_word)),
    ]);
    let result = scope.make_simple_vector(runtime, &values)?;
    Ok(scope.get(result).as_word())
}

/// Make an EQL-specializer descriptor understood by this module.
///
/// # Errors
/// Returns an object error when the descriptor allocation fails.
pub fn make_eql_specializer(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let values = scope.root_many(&[Local::from_word(Word::fixnum(1)), Local::from_word(object)]);
    let result = scope.make_simple_vector(runtime, &values)?;
    Ok(scope.get(result).as_word())
}

fn vector_field(ctx: &ThreadContext, object: Word, field: usize) -> Result<Word, ObjectError> {
    simple_vector_ref(ctx, object, field)
}

fn class_field(ctx: &ThreadContext, class: Word, field: usize) -> Result<Word, ObjectError> {
    vector_field(ctx, class, field)
}

fn slot_field(ctx: &ThreadContext, slot: Word, field: usize) -> Result<Word, ObjectError> {
    vector_field(ctx, slot, field)
}

fn instance_arg(ctx: &ThreadContext, object: Word) -> Result<Instance, ObjectError> {
    match classify_object(ctx, object) {
        ObjectRef::Instance(_) => Ok(Instance::from_word(object)),
        _ => Err(ObjectError::TypeError),
    }
}

fn location_arg(ctx: &ThreadContext, slot: Word) -> Result<usize, ObjectError> {
    let location = slot_field(ctx, slot, SLOT_LOCATION)?;
    let fixnum = Fixnum::try_from_word(location).map_err(|_| ObjectError::TypeError)?;
    usize::try_from(fixnum.value()).map_err(|_| ObjectError::TypeError)
}

fn class_precedence_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let linearization = class_precedence_order(scope.context(), class)?;
    let result: HandleVec<'_, Word> = scope.root_many(
        &linearization
            .into_iter()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let result = scope.make_simple_vector(runtime, &result)?;
    Ok(scope.get(result).as_word())
}

/// The class precedence list of `class`, most specific first, in the order of
/// CLHS 4.3.5.
///
/// # Errors
/// Returns an object error when the superclass graph has no consistent order.
pub fn class_precedence_order(ctx: &ThreadContext, class: Word) -> Result<Vec<Word>, ObjectError> {
    let mut graph: Vec<(Word, Vec<Word>)> = Vec::new();
    let mut pending = vec![class];
    while let Some(next) = pending.pop() {
        if graph.iter().any(|(known, _)| *known == next) {
            continue;
        }
        let parents = direct_superclasses(ctx, next)?;
        pending.extend_from_slice(&parents);
        graph.push((next, parents));
    }
    let mut order: Vec<Word> = Vec::with_capacity(graph.len());
    while order.len() < graph.len() {
        // Each class precedes its first direct superclass, and each direct
        // superclass precedes the next one.
        let is_free = |candidate: Word| {
            !order.contains(&candidate)
                && graph.iter().all(|(owner, parents)| {
                    std::iter::once(owner)
                        .chain(parents)
                        .zip(parents)
                        .all(|(before, after)| *after != candidate || order.contains(before))
                })
        };
        let chosen = order
            .iter()
            .rev()
            .find_map(|placed| {
                graph
                    .iter()
                    .find(|(known, _)| known == placed)
                    .and_then(|(_, parents)| parents.iter().copied().find(|p| is_free(*p)))
            })
            .or_else(|| is_free(class).then_some(class))
            .ok_or(ObjectError::Layout)?;
        order.push(chosen);
    }
    Ok(order)
}

fn direct_superclasses(ctx: &ThreadContext, class: Word) -> Result<Vec<Word>, ObjectError> {
    let direct = class_field(ctx, class, CLASS_DIRECT_SUPERCLASS)?;
    if direct == Word::NIL {
        return Ok(Vec::new());
    }
    if !direct.is_cons() {
        return Ok(vec![direct]);
    }
    let mut parents = Vec::new();
    let mut current = direct;
    while current != Word::NIL {
        if !current.is_cons() {
            return Err(ObjectError::Layout);
        }
        parents.push(car(ctx, current)?);
        current = ncl_object::cdr(ctx, current)?;
    }
    Ok(parents)
}

fn class_precedence_list_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    class_precedence_list(ctx, runtime, args.required(0)?)
}

fn class_slots_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    let field = if simple_vector_length(ctx, class)? > CLASS_EFFECTIVE_SLOTS {
        CLASS_EFFECTIVE_SLOTS
    } else {
        CLASS_SLOTS
    };
    class_field(ctx, class, field)
}

fn class_direct_slots_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // The descriptor's slot field is the direct slot metadata.  CLASS-SLOTS
    // computes the effective metadata across the superclass chain.
    class_field(ctx, args.required(0)?, CLASS_SLOTS)
}

fn class_direct_superclasses_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let class = args.required(0)?;
    let parents = class_field(scope.context(), class, CLASS_DIRECT_SUPERCLASS)?;
    let mut direct = Vec::new();
    let mut current = parents;
    while current != Word::NIL {
        if current.is_cons() {
            let parent = car(scope.context(), current)?;
            direct.push(parent);
            current = ncl_object::cdr(scope.context(), current)?;
        } else {
            direct.push(current);
            break;
        }
    }
    let locals = direct.into_iter().map(Local::from_word).collect::<Vec<_>>();
    let result: HandleVec<'_, Word> = scope.root_many(&locals);
    let result = scope.make_simple_vector(runtime, &result)?;
    Ok(scope.get(result).as_word())
}

fn class_finalized_p_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    let finalized = simple_vector_length(ctx, class)? > CLASS_EFFECTIVE_SLOTS
        && class_field(ctx, class, CLASS_EFFECTIVE_SLOTS)? != Word::NIL
        && class_is_finalized(ctx, class)?;
    Ok(if finalized { Word::TRUE } else { Word::NIL })
}

fn slot_definition_name_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    slot_field(ctx, args.required(0)?, SLOT_NAME)
}

fn slot_definition_location_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    slot_field(ctx, args.required(0)?, SLOT_LOCATION)
}

fn checked_instance_for_class(
    ctx: &ThreadContext,
    class: Word,
    object: Word,
) -> Result<Instance, ObjectError> {
    let instance = instance_arg(ctx, object)?;
    if instance_class(ctx, instance)? != class {
        return Err(ObjectError::TypeError);
    }
    Ok(instance)
}

fn slot_value_using_class_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    let instance = checked_instance_for_class(ctx, class, args.required(1)?)?;
    let location = location_arg(ctx, args.required(2)?)?;
    crate::initialization::read_slot(ctx, instance, location)
}

fn slot_boundp_using_class_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    let instance = checked_instance_for_class(ctx, class, args.required(1)?)?;
    let location = location_arg(ctx, args.required(2)?)?;
    let value = crate::initialization::read_slot(ctx, instance, location)?;
    Ok(if value == Word::UNBOUND {
        Word::NIL
    } else {
        Word::TRUE
    })
}

fn slot_makunbound_using_class_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    let instance = checked_instance_for_class(ctx, class, args.required(1)?)?;
    let location = location_arg(ctx, args.required(2)?)?;
    // check-added-lines: allow(unbound) unbinding a slot stores this marker
    crate::initialization::write_slot(ctx, instance, location, Word::UNBOUND)?;
    Ok(instance.as_word())
}

fn eql_specializer_object_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    vector_field(ctx, args.required(0)?, EQL_SPECIALIZER_OBJECT)
}

/// Build the implementation passed to `Runtime::register_builtin`.
#[must_use]
pub fn implementation(descriptor: MopBuiltinDescriptor) -> BuiltinImplementation {
    BuiltinImplementation::direct(descriptor.builtin, descriptor.callback)
}

include!("mop_class_state.rs");
