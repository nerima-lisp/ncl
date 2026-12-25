//! Slot-initarg metadata for `MAKE-CONDITION` and `DEFINE-CONDITION`.
//!
//! A condition instance (see [`crate::class`]) is a plain positional vector
//! of slot values; nothing about its shape is self-describing. `MAKE-CONDITION`
//! needs a way to map `:initarg` keywords onto slot positions for an
//! arbitrary condition class, built-in or user-defined via `DEFINE-CONDITION`.
//!
//! This module stores that mapping in the class descriptor's third slot as a
//! list of the class's *direct* slots, each `(name initargs . initform)`:
//! `name` is the slot's symbol for a `DEFINE-CONDITION` slot and a string for
//! a built-in one, so the two never collide; `initargs` is a list;
//! `initform` is `NIL` or a zero-argument function. A `DEFINE-CONDITION`
//! descriptor keeps its `:default-initargs` as `(initarg . thunk)` conses.
//!
//! An instance holds one value per *effective* slot, ordered from the most
//! general class to the most specific one, so a built-in class with a single
//! line of ancestors keeps the positional layout Rust constructors rely on.
//!
//! This format is private to `ncl-conditions`: `ncl-clos` finds the slots of a
//! condition with [`crate::ConditionClass::slot_position`], so there is no
//! cross-crate format to keep in sync.

use ncl_object::{
    CellError, HeapRootedWord, HeapRootedWords, Instance, LispError, ObjectError, Package, Runtime,
    ThreadContext, Word, car, cdr, make_cons, make_string, simple_vector_length, simple_vector_ref,
    simple_vector_set, typed::ConditionErrorData,
};

use crate::class::{NAME_SLOT, class_named, direct_parents, string_words_equal, superclass_of};

/// Index of the slot-specification slot in a class descriptor.
pub const SLOTS_SLOT: usize = NAME_SLOT + 2;

/// Index of the optional `DEFINE-CONDITION` `:report` slot. Only class
/// descriptors built by `DEFINE-CONDITION-CLASS` are long enough to carry
/// this slot; built-in classes stay at their original length and report
/// through [`crate::register::condition_report`]'s class-name dispatch
/// instead.
pub const REPORT_SLOT: usize = NAME_SLOT + 3;

/// Index of a `DEFINE-CONDITION` descriptor's `:default-initargs`.
pub const DEFAULT_INITARGS_SLOT: usize = NAME_SLOT + 4;

/// One slot's initarg metadata: the keyword (or `NIL`) and the default-value
/// thunk (or `NIL`).
#[derive(Clone, Copy)]
pub struct SlotSpec {
    /// The `:initarg` keyword accepted for this slot, or `NIL`.
    pub initarg: Word,
    /// A zero-argument function producing the default value, or `NIL`.
    pub initform: Word,
}

/// Declare `specs` as the direct slots of a built-in class, each named after
/// its initarg.
///
/// # Errors
/// Returns an object-layer error when the list cannot be allocated or the
/// class descriptor cannot be updated.
pub fn set_slot_specs(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
    specs: &[SlotSpec],
) -> Result<(), ObjectError> {
    let mut words = Vec::new();
    for spec in specs {
        words.push(spec.initarg);
        words.push(spec.initform);
    }
    let words = HeapRootedWords::new(ctx, &words)?;
    let class = HeapRootedWord::new(ctx, class)?;
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    let entry = HeapRootedWord::new(ctx, Word::NIL)?;
    let initargs = HeapRootedWord::new(ctx, Word::NIL)?;
    let name = HeapRootedWord::new(ctx, Word::NIL)?;
    let (pairs, _) = words.as_slice().as_chunks::<2>();
    for pair in pairs.iter().rev() {
        let [initarg, initform] = pair;
        let text = crate::register::symbol_text(ctx, initarg.get())?;
        name.set(make_string(
            ctx,
            runtime,
            &text.chars().collect::<Vec<_>>(),
        )?);
        initargs.set(make_cons(ctx, runtime, initarg.get(), Word::NIL)?);
        entry.set(make_cons(ctx, runtime, initargs.get(), initform.get())?);
        entry.set(make_cons(ctx, runtime, name.get(), entry.get())?);
        list.set(make_cons(ctx, runtime, entry.get(), list.get())?);
    }
    simple_vector_set(ctx, class.get(), SLOTS_SLOT, list.get())
}

fn list_words(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut words = Vec::new();
    while list != Word::NIL {
        words.push(car(ctx, list)?);
        list = cdr(ctx, list)?;
    }
    Ok(words)
}

/// The condition classes `class` inherits from, itself included, ordered from
/// the most general to the most specific. Of two unrelated superclasses the
/// left one counts as the more specific.
pub fn general_first(
    ctx: &ThreadContext,
    class: Word,
    order: &mut Vec<Word>,
) -> Result<(), ObjectError> {
    if order.contains(&class) {
        return Ok(());
    }
    // `CONDITION`'s own superclass is the `T` class, which declares no
    // condition slots.
    for parent in direct_parents(ctx, superclass_of(ctx, class)?)?
        .into_iter()
        .rev()
    {
        if class_named(ctx, parent, "CONDITION")? {
            general_first(ctx, parent, order)?;
        }
    }
    order.push(class);
    Ok(())
}

/// One slot of a condition instance: its name and the direct declarations that
/// contribute to it, general first. The words are valid until the next
/// allocation.
struct EffectiveSlot {
    name: Word,
    declarations: Vec<Word>,
}

fn same_slot_name(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    if left == right {
        return Ok(true);
    }
    Ok(crate::register::string_text(ctx, left).is_some()
        && crate::register::string_text(ctx, right).is_some()
        && string_words_equal(ctx, left, right)?)
}

fn effective_slots(ctx: &ThreadContext, class: Word) -> Result<Vec<EffectiveSlot>, ObjectError> {
    let mut order = Vec::new();
    general_first(ctx, class, &mut order)?;
    let mut slots: Vec<EffectiveSlot> = Vec::new();
    for ancestor in order {
        for entry in list_words(ctx, simple_vector_ref(ctx, ancestor, SLOTS_SLOT)?)? {
            let name = car(ctx, entry)?;
            let declaration = cdr(ctx, entry)?;
            let mut existing = None;
            for slot in &mut slots {
                if same_slot_name(ctx, slot.name, name)? {
                    existing = Some(slot);
                    break;
                }
            }
            match existing {
                Some(slot) => slot.declarations.push(declaration),
                None => slots.push(EffectiveSlot {
                    name,
                    declarations: vec![declaration],
                }),
            }
        }
    }
    Ok(slots)
}

impl crate::ConditionClass {
    /// The position in an instance of the slot that `DEFINE-CONDITION` named
    /// with the symbol `name`, or `None` when the class has no such slot.
    ///
    /// # Errors
    /// Returns an object-layer error when a class descriptor is malformed.
    pub fn slot_position(
        self,
        ctx: &ThreadContext,
        name: Word,
    ) -> Result<Option<usize>, ObjectError> {
        Ok(effective_slots(ctx, self.as_word())?
            .iter()
            .position(|slot| slot.name == name))
    }
}

/// Read the slot of `condition` whose name satisfies `is_named`.
fn slot_where(
    ctx: &ThreadContext,
    condition: Word,
    is_named: impl Fn(Word) -> bool,
) -> Result<Word, ObjectError> {
    let class = crate::condition_class_of(ctx, condition)
        .map_err(|_| ObjectError::TypeError)?
        .as_word();
    let index = effective_slots(ctx, class)?
        .iter()
        .position(|slot| is_named(slot.name))
        .ok_or(ObjectError::TypeError)?;
    ncl_object::slot_ref(ctx, Instance::from_word(condition), index)
}

/// Read a built-in slot, such as `DATUM`, of a condition or of an instance of
/// one of its subclasses.
///
/// # Errors
/// Returns a type error when `condition` is not a condition with that slot.
pub fn builtin_slot(ctx: &ThreadContext, condition: Word, name: &str) -> Result<Word, ObjectError> {
    slot_where(ctx, condition, |slot| {
        crate::register::string_text(ctx, slot).is_some_and(|text| text == name)
    })
}

/// Read the `DEFINE-CONDITION` slot named by the symbol `name`.
///
/// # Errors
/// Returns a type error when `condition` is not a condition with that slot, and
/// an `UNBOUND-SLOT` error when `SLOT-MAKUNBOUND` emptied the slot.
pub fn named_slot(
    ctx: &mut ThreadContext,
    condition: Word,
    name: Word,
) -> Result<Word, ObjectError> {
    let value = slot_where(ctx, condition, |slot| slot == name)?;
    // check-added-lines: allow(unbound) the marker must not reach Lisp code
    if value == Word::UNBOUND {
        ctx.set_pending_lisp_error(LispError::CellError(CellError::UnboundSlot {
            instance: condition,
            name,
        }));
        return Err(ObjectError::TypeError);
    }
    Ok(value)
}

/// Read a standard slot for a builtin: a wrong argument is reported as a
/// `TYPE-ERROR` naming `class_name`.
///
/// # Errors
/// Returns a type error when `condition` is not a condition with that slot.
pub fn read_builtin_slot(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    condition: Word,
    class_name: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    if let Ok(value) = builtin_slot(ctx, condition, name) {
        return Ok(value);
    }
    let datum = HeapRootedWord::new(ctx, condition)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (expected_type, _) = Package::from_word(package).intern(ctx, runtime, class_name)?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Err(ObjectError::TypeError)
}

/// The class's default initargs as `(initarg . thunk)` conses, the most
/// specific class first.
fn default_initargs(ctx: &ThreadContext, class: Word) -> Result<Vec<Word>, ObjectError> {
    let mut order = Vec::new();
    general_first(ctx, class, &mut order)?;
    let mut defaults = Vec::new();
    for ancestor in order.into_iter().rev() {
        if simple_vector_length(ctx, ancestor)? > DEFAULT_INITARGS_SLOT {
            defaults.extend(list_words(
                ctx,
                simple_vector_ref(ctx, ancestor, DEFAULT_INITARGS_SLOT)?,
            )?);
        }
    }
    Ok(defaults)
}

/// Intern a keyword symbol in the `KEYWORD` package.
///
/// # Errors
/// Returns an object-layer error when the package or symbol cannot be
/// created.
pub fn keyword(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "KEYWORD")?;
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .map(|(symbol, _)| symbol)
}

/// Build a condition instance of `class`, filling its slots from `initargs`
/// (a flat keyword/value list, as `MAKE-CONDITION` and `ERROR`/`SIGNAL`/`WARN`
/// each receive when given a condition-type-designator argument), then from
/// the class's default initargs, and finally from each slot's `:initform`
/// thunk, or `NIL`.
///
/// This is the one instantiation path both `MAKE-CONDITION` and the
/// `ERROR`/`SIGNAL`/`WARN`/`CERROR` symbol-plus-initargs calling convention
/// share, so a type's slot-initarg metadata only has to be right once.
///
/// # Errors
/// Returns an object-layer error when allocation, the class's slot-spec
/// list, or an initform thunk invocation fails.
pub fn instantiate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
    initargs: &HeapRootedWords,
) -> Result<Word, ObjectError> {
    let class = HeapRootedWord::new(ctx, class)?;
    // Alternating initarg and value; the first occurrence of an initarg wins.
    let mut arguments = HeapRootedWords::default();
    for pair in initargs.as_slice().chunks(2) {
        if let [key, value @ ..] = pair {
            arguments.push(ctx, key.get())?;
            arguments.push(ctx, value.first().map_or(Word::NIL, HeapRootedWord::get))?;
        }
    }

    let mut defaults = HeapRootedWords::default();
    for default in default_initargs(ctx, class.get())? {
        defaults.push(ctx, default)?;
    }
    for default in defaults.iter() {
        let key = car(ctx, default.get())?;
        if argument_position(&arguments, |candidate| candidate == key).is_some() {
            continue;
        }
        let thunk = cdr(ctx, default.get())?;
        let value = ctx.invoke_condition_handler(thunk, &[])?;
        let value = HeapRootedWord::new(ctx, value)?;
        // `key` is read again: the thunk may have moved it.
        arguments.push(ctx, car(ctx, default.get())?)?;
        arguments.push(ctx, value.get())?;
    }

    // Per slot, the supplying argument's position and otherwise the thunk.
    let mut positions = Vec::new();
    let mut initforms = HeapRootedWords::default();
    for slot in effective_slots(ctx, class.get())? {
        let mut initargs = Vec::new();
        let mut initform = Word::NIL;
        for declaration in slot.declarations {
            initargs.extend(list_words(ctx, car(ctx, declaration)?)?);
            let declared = cdr(ctx, declaration)?;
            if declared != Word::NIL {
                initform = declared;
            }
        }
        positions.push(argument_position(&arguments, |key| initargs.contains(&key)));
        initforms.push(ctx, initform)?;
    }

    let mut values = HeapRootedWords::default();
    for (position, initform) in positions.into_iter().zip(initforms.iter()) {
        let initform = initform.get();
        let value = match position {
            Some(position) => arguments.get(position).ok_or(ObjectError::Layout)?.get(),
            None if initform != Word::NIL => ctx.invoke_condition_handler(initform, &[])?,
            None => Word::NIL,
        };
        values.push(ctx, value)?;
    }
    let values = values
        .as_slice()
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    crate::make_condition(
        ctx,
        runtime,
        crate::ConditionClass::from_word(class.get()),
        &values,
    )
    .map_err(crate::condition_builtins::condition_object_error)
}

/// The position of the value of the first initarg that satisfies `matches`.
fn argument_position(arguments: &HeapRootedWords, matches: impl Fn(Word) -> bool) -> Option<usize> {
    arguments
        .as_slice()
        .iter()
        .step_by(2)
        .position(|key| matches(key.get()))
        .map(|pair| pair * 2 + 1)
}
