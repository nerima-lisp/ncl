/// The position of a slot in the instances of `class`, or `None` when the class
/// has no slot of that name. `condition` is its `is_condition_descriptor`.
fn slot_index(
    ctx: &ThreadContext,
    class: Word,
    condition: bool,
    designator: Word,
) -> Result<Option<usize>, ObjectError> {
    if let Ok(index) = Fixnum::try_from_word(designator) {
        return usize::try_from(index.value())
            .map(Some)
            .map_err(|_| ObjectError::TypeError);
    }
    if condition {
        return ncl_conditions::ConditionClass::from_word(class).slot_position(ctx, designator);
    }
    let slots = simple_vector_ref(ctx, class, CLASS_EFFECTIVE_SLOTS)?;
    for (index, descriptor) in simple_vector_words(ctx, slots)?.into_iter().enumerate() {
        if slot_key(ctx, descriptor)? == designator {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// The slot that the first two arguments of a slot function designate.
#[derive(Clone, Copy)]
struct SlotPlace {
    instance: Instance,
    designator: Word,
    /// Whether the instance is a condition, which has no class-allocated slots.
    condition: bool,
    /// `None` when the class of the instance has no such slot.
    index: Option<usize>,
}

fn slot_place(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<SlotPlace, ObjectError> {
    let instance = instance_arg(ctx, args.required(0)?)?;
    let designator = args.required(1)?;
    let class = instance_class(ctx, instance)?;
    let condition = is_condition_descriptor(ctx, class)?;
    Ok(SlotPlace {
        instance,
        designator,
        condition,
        index: slot_index(ctx, class, condition, designator)?,
    })
}

/// The stored word of a slot, which is the unbound marker for an unbound slot,
/// or `None` for a missing slot. The marker must not reach Lisp code.
fn stored_slot(ctx: &ThreadContext, place: SlotPlace) -> Result<Option<Word>, ObjectError> {
    let Some(index) = place.index else {
        return Ok(None);
    };
    if place.condition {
        return slot_ref(ctx, place.instance, index).map(Some);
    }
    initialization::read_slot(ctx, place.instance, index).map(Some)
}

/// Store `value` in the slot of `place`, whose position is `index`.
fn store_slot(
    ctx: &mut ThreadContext,
    place: SlotPlace,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    if place.condition {
        return slot_set(ctx, place.instance, index, value);
    }
    initialization::write_slot(ctx, place.instance, index, value)
}

/// The access that found no slot, as CLHS SLOT-MISSING names it.
#[derive(Clone, Copy)]
enum SlotOperation {
    Read,
    Write,
    Boundp,
    Makunbound,
}

impl SlotOperation {
    const fn symbol_name(self) -> &'static str {
        match self {
            Self::Read => "SLOT-VALUE",
            Self::Write => "SETF",
            Self::Boundp => "SLOT-BOUNDP",
            Self::Makunbound => "SLOT-MAKUNBOUND",
        }
    }
}

/// Call the generic function `name` on the class of `instance`, `instance` and
/// `details`, and keep its primary value.
fn call_slot_function<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
    instance: ncl_object::Handle<'ctx>,
    details: &[ncl_object::Handle<'ctx>],
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let class = instance_class(
        scope.context(),
        Instance::from_word(scope.get(instance).as_word()),
    )?;
    let class = scope.root(Local::from_word(class));
    let function = scope.intern(runtime, COMMON_LISP, name)?;
    let mut arguments = scope.root_many(&[]);
    let subject = [class, instance];
    for argument in subject.iter().chain(details).copied() {
        push_helper_handle(scope, &mut arguments, argument);
    }
    let result = scope.call_function(
        runtime,
        function,
        &arguments,
        &mut BuiltinFunctionCaller,
        values,
    )?;
    values.clear();
    Ok(result)
}

/// Call SLOT-MISSING, and return what CLHS makes `operation` return after it.
fn slot_missing(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    place: SlotPlace,
    new_value: Option<Word>,
    operation: SlotOperation,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance = scope.root(Local::from_word(place.instance.as_word()));
    let slot_name = scope.root(Local::from_word(place.designator));
    let new_value = new_value.map(|value| scope.root(Local::from_word(value)));
    let operation_name = scope.intern(runtime, COMMON_LISP, operation.symbol_name())?;
    let details = [slot_name, operation_name]
        .into_iter()
        .chain(new_value)
        .collect::<Vec<_>>();
    let result = call_slot_function(
        &mut scope,
        runtime,
        "SLOT-MISSING",
        instance,
        &details,
        values,
    )?;
    let result = scope.get(result).as_word();
    Ok(match operation {
        SlotOperation::Read => result,
        SlotOperation::Boundp if result == Word::NIL => Word::NIL,
        SlotOperation::Boundp => Word::TRUE,
        SlotOperation::Write | SlotOperation::Makunbound => {
            scope.get(new_value.unwrap_or(instance)).as_word()
        }
    })
}

fn slot_value_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let place = slot_place(ctx, args)?;
    let Some(value) = stored_slot(ctx, place)? else {
        return slot_missing(ctx, runtime, place, None, SlotOperation::Read, values);
    };
    if !value.is_unbound() {
        return Ok(value);
    }
    let mut scope = Scope::new(ctx);
    let instance = scope.root(Local::from_word(place.instance.as_word()));
    let slot_name = scope.root(Local::from_word(place.designator));
    let result = call_slot_function(
        &mut scope,
        runtime,
        "SLOT-UNBOUND",
        instance,
        &[slot_name],
        values,
    )?;
    Ok(scope.get(result).as_word())
}

fn slot_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let place = slot_place(ctx, args)?;
    let value = args.required(2)?;
    let Some(index) = place.index else {
        return slot_missing(
            ctx,
            runtime,
            place,
            Some(value),
            SlotOperation::Write,
            values,
        );
    };
    store_slot(ctx, place, index, value)?;
    Ok(value)
}

fn slot_boundp_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let place = slot_place(ctx, args)?;
    Ok(match stored_slot(ctx, place)? {
        None => return slot_missing(ctx, runtime, place, None, SlotOperation::Boundp, values),
        Some(value) if value.is_unbound() => Word::NIL,
        Some(_) => Word::TRUE,
    })
}

fn slot_makunbound_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let place = slot_place(ctx, args)?;
    let Some(index) = place.index else {
        return slot_missing(ctx, runtime, place, None, SlotOperation::Makunbound, values);
    };
    store_slot(ctx, place, index, Word::UNBOUND)?; // check-added-lines: allow(unbound) SLOT-MAKUNBOUND stores the marker
    Ok(place.instance.as_word())
}

/// Install the initfunction of a direct slot. Subclasses share the descriptor
/// vector, so they see the function too.
fn set_initfunction_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = class_designator(ctx, runtime, args.required(0)?)?;
    let slot_name = args.required(1)?;
    let slots = simple_vector_ref(ctx, class, CLASS_SLOTS)?;
    for index in 0..simple_vector_length(ctx, slots)? {
        let descriptor = simple_vector_ref(ctx, slots, index)?;
        if slot_key(ctx, descriptor)? == slot_name {
            ncl_object::simple_vector_set(ctx, descriptor, 2, args.required(2)?)?;
            advance_class_generation(&mut Scope::new(ctx), runtime)?;
            return Ok(Word::NIL);
        }
    }
    Err(ObjectError::TypeError)
}

#[cfg(test)]
#[path = "tests/slot_access_tests.rs"]
mod slot_access_tests;

#[cfg(test)]
#[path = "tests/slot_names_tests.rs"]
mod slot_names_tests;
