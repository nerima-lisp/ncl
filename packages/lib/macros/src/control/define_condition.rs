//! `DEFINE-CONDITION` (C1), expanded onto
//! `NCL-EXT::DEFINE-CONDITION-CLASS`/`NCL-EXT::CONDITION-SLOT-REF`.
//!
//! Slots are identified by name, so `NCL-CONDITIONS` can merge inherited ones
//! when it builds an instance or reads a slot.

use super::handler_bind::symbol_named;
use super::handler_case::{cons_list, form, intern, word_handle};
use ncl_object::{Handle, HeapRootedWord, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

struct Slot<'ctx> {
    name: Handle<'ctx>,
    initargs: Vec<Handle<'ctx>>,
    initform: Option<Handle<'ctx>>,
    readers: Vec<Handle<'ctx>>,
}

fn parse_slot<'ctx>(
    scope: &mut Scope<'ctx>,
    spec: Handle<'ctx>,
) -> std::result::Result<Slot<'ctx>, ObjectError> {
    let spec_word = scope.get(spec).as_word();
    let mut slot = Slot {
        name: spec,
        initargs: Vec::new(),
        initform: None,
        readers: Vec::new(),
    };
    if spec_word != Word::NIL && !spec_word.is_cons() {
        ncl_object::symbol_name(scope.context(), spec_word)?;
        return Ok(slot);
    }
    let parts = scope.list_to_handle_vec(Local::from_word(spec_word))?;
    let parts_slice = parts.as_slice();
    slot.name = parts_slice.first().copied().ok_or(ObjectError::TypeError)?;
    for &[key, value] in parts_slice.get(1..).unwrap_or(&[]).as_chunks::<2>().0 {
        let key_word = scope.get(key).as_word();
        if symbol_named(scope.context(), key_word, "INITARG") {
            slot.initargs.push(value);
        } else if symbol_named(scope.context(), key_word, "INITFORM") {
            slot.initform = Some(value);
        } else if symbol_named(scope.context(), key_word, "READER")
            || symbol_named(scope.context(), key_word, "ACCESSOR")
        {
            slot.readers.push(value);
        }
    }
    Ok(slot)
}

/// `(lambda () form)`.
fn thunk<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    body: Handle<'ctx>,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let empty_lambda_list = word_handle(scope, Word::NIL);
    form(scope, runtime, "LAMBDA", &[empty_lambda_list, body])
}

/// `(list element*)`, or `NIL` without elements.
fn list_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    elements: &[Handle<'ctx>],
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    if elements.is_empty() {
        return Ok(word_handle(scope, Word::NIL));
    }
    let list_operator = intern(scope, runtime, "LIST")?;
    let rest = cons_list(scope, runtime, elements)?;
    scope.make_cons(runtime, list_operator, rest)
}

pub(super) fn report_designator<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    value: Handle<'ctx>,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let report = scope.get(value).as_word();
    if report.is_cons() || ncl_object::symbol_name(scope.context(), report).is_ok() {
        form(scope, runtime, "FUNCTION", &[value])
    } else {
        Ok(value)
    }
}

/// The form building the slot declarations, and the reader definitions.
fn expand_slots<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class_name: Handle<'ctx>,
    specs: &[Handle<'ctx>],
) -> std::result::Result<(Handle<'ctx>, Vec<Handle<'ctx>>), ObjectError> {
    let mut spec_forms = Vec::with_capacity(specs.len());
    let mut reader_forms = Vec::new();
    for spec in specs {
        let slot = parse_slot(scope, *spec)?;
        let initargs = cons_list(scope, runtime, &slot.initargs)?;
        let initargs = form(scope, runtime, "QUOTE", &[initargs])?;
        let initform = match slot.initform {
            Some(initform) => thunk(scope, runtime, initform)?,
            None => word_handle(scope, Word::NIL),
        };
        let declaration = form(scope, runtime, "CONS", &[initargs, initform])?;
        let quoted_slot = form(scope, runtime, "QUOTE", &[slot.name])?;
        spec_forms.push(form(scope, runtime, "CONS", &[quoted_slot, declaration])?);

        for reader in slot.readers {
            let instance_parameter = super::handler_case::fresh(scope, runtime)?;
            let lambda_list = cons_list(scope, runtime, &[instance_parameter])?;
            // Classes may share a reader over differently named slots, so the
            // reader records which slot each class declared it for.
            let quoted_reader = form(scope, runtime, "QUOTE", &[reader])?;
            let indicator = scope.intern(runtime, "KEYWORD", "CONDITION-SLOTS")?;
            let names = form(scope, runtime, "GET", &[quoted_reader, indicator])?;
            let entry = form(scope, runtime, "CONS", &[class_name, quoted_slot])?;
            let added = form(scope, runtime, "CONS", &[entry, names])?;
            reader_forms.push(form(scope, runtime, "SETF", &[names, added])?);
            let body = form(
                scope,
                runtime,
                "NCL-EXT::CONDITION-SLOT-REF",
                &[instance_parameter, names],
            )?;
            reader_forms.push(form(scope, runtime, "DEFUN", &[reader, lambda_list, body])?);
        }
    }
    Ok((list_form(scope, runtime, &spec_forms)?, reader_forms))
}

/// Expand `(define-condition name (parent*) (slot-spec*) option*)`.
pub(super) fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[HeapRootedWord],
) -> Result {
    let name = values.first().ok_or(ObjectError::TypeError)?;
    ncl_types::declaration_names::check_type_name(ctx, runtime, name.get())?;
    let mut scope = Scope::new(ctx);
    let name = word_handle(&mut scope, name.get());
    let option_words: Vec<Local<'_>> = values
        .get(3..)
        .unwrap_or(&[])
        .iter()
        .map(|value| Local::from_word(value.get()))
        .collect();
    let option_handles = scope.root_many(&option_words);

    let quoted_name = form(&mut scope, runtime, "QUOTE", &[name])?;
    let parents = word_handle(
        &mut scope,
        values.get(1).ok_or(ObjectError::TypeError)?.get(),
    );
    let quoted_parents = form(&mut scope, runtime, "QUOTE", &[parents])?;

    let slot_specs_word = values.get(2).ok_or(ObjectError::TypeError)?.get();
    let slot_words = scope.list_to_handle_vec(Local::from_word(slot_specs_word))?;
    let (slots_form, extra_forms) =
        expand_slots(&mut scope, runtime, quoted_name, slot_words.as_slice())?;

    let mut report_form = word_handle(&mut scope, Word::NIL);
    let mut default_forms = Vec::new();
    for option_handle in option_handles.as_slice() {
        let option_word = scope.get(*option_handle).as_word();
        let parts = scope.list_to_handle_vec(Local::from_word(option_word))?;
        let parts_slice = parts.as_slice();
        let Some((head, arguments)) = parts_slice.split_first() else {
            continue;
        };
        let head_word = scope.get(*head).as_word();
        if symbol_named(scope.context(), head_word, "REPORT")
            && let Some(value) = arguments.first().copied()
        {
            report_form = report_designator(&mut scope, runtime, value)?;
        } else if symbol_named(scope.context(), head_word, "DEFAULT-INITARGS") {
            for &[initarg, value] in arguments.as_chunks::<2>().0 {
                let initarg = form(&mut scope, runtime, "QUOTE", &[initarg])?;
                let value = thunk(&mut scope, runtime, value)?;
                default_forms.push(form(&mut scope, runtime, "CONS", &[initarg, value])?);
            }
        }
    }
    let defaults_form = list_form(&mut scope, runtime, &default_forms)?;

    let define_call = form(
        &mut scope,
        runtime,
        "NCL-EXT::DEFINE-CONDITION-CLASS",
        &[
            quoted_name,
            quoted_parents,
            slots_form,
            report_form,
            defaults_form,
        ],
    )?;
    let mut all_forms = vec![define_call];
    all_forms.extend(extra_forms);
    all_forms.push(quoted_name);
    let progn_form = form(&mut scope, runtime, "PROGN", &all_forms)?;
    Ok(scope.get(progn_form).as_word())
}
