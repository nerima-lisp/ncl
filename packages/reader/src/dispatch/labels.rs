//! `#n=` and `#n#`: labelled forms and references to them.

use std::collections::HashSet;

use ncl_arrays::{array_row_major_ref, array_row_major_set};
use ncl_object::{
    HeapRootedWord, ObjectRef, Runtime, ThreadContext, Word, array_dimensions, car, cdr,
    classify_object, make_string, make_symbol, rplaca, rplacd, structure_layout, structure_ref,
    structure_set,
};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{Label, ReadOptions, ReaderLabels, read_form};

/// Read a `#n=` label definition and store the form for `#n#` references.
///
/// A reference inside the form itself reads as a placeholder symbol, which is
/// replaced by the form once that is complete.
pub(super) fn read_label(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
    label: i64,
) -> Result<Word, ReadError> {
    if matches!(labels.get(&label), Some(Label::Open(_))) {
        return Err(ReadError::InvalidNumber(format!(
            "label #{label}= inside its own form"
        )));
    }
    labels.insert(label, Label::Open(None));
    let form =
        read_form(ctx, runtime, source, opts, rt, labels)?.ok_or(ReadError::UnexpectedEof)?;
    let form = HeapRootedWord::new(ctx, form)?;
    if let Some(Label::Open(Some(placeholder))) = labels.remove(&label) {
        if form.get() == placeholder.get() {
            return Err(ReadError::InvalidNumber(format!(
                "label #{label}= names only itself"
            )));
        }
        replace(ctx, runtime, form.get(), placeholder.get())?;
        for label in labels.values() {
            if let Label::Read(alias) = label
                && alias.get() == placeholder.get()
            {
                alias.set(form.get());
            }
        }
    }
    let word = form.get();
    labels.insert(label, Label::Read(form));
    Ok(word)
}

/// Read a `#n#` reference to a labelled form.
pub(super) fn read_label_ref(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    labels: &mut ReaderLabels,
    label: i64,
) -> Result<Word, ReadError> {
    match labels.get(&label) {
        Some(Label::Read(form) | Label::Open(Some(form))) => return Ok(form.get()),
        Some(Label::Open(None)) => {}
        None => {
            return Err(ReadError::InvalidNumber(format!(
                "undefined label #{label}"
            )));
        }
    }
    let name = make_string(ctx, runtime, &['#'])?;
    let name = HeapRootedWord::new(ctx, name)?;
    let symbol = make_symbol(ctx, runtime, name.get())?;
    let placeholder = HeapRootedWord::new(ctx, symbol)?;
    labels.insert(label, Label::Open(Some(placeholder)));
    Ok(symbol)
}

/// Replace every `placeholder` reachable from `form` with `form`.
///
/// Nothing here allocates in the Lisp heap, so the words stay valid throughout.
/// Each object is entered once, which ends the walk on circular structure.
fn replace(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Word,
    placeholder: Word,
) -> Result<(), ReadError> {
    // check-added-lines: allow(word-table) no collection can move an object during the walk
    let mut seen: HashSet<Word> = HashSet::new();
    let mut pending = vec![form];
    while let Some(object) = pending.pop() {
        if !seen.insert(object) {
            continue;
        }
        if object.is_cons() {
            let (first, rest) = (car(ctx, object)?, cdr(ctx, object)?);
            if first == placeholder {
                rplaca(ctx, object, form)?;
            }
            if rest == placeholder {
                rplacd(ctx, object, form)?;
            }
            pending.extend([rest, first]);
            continue;
        }
        let kind = classify_object(ctx, object);
        if matches!(kind, ObjectRef::SimpleVector(_) | ObjectRef::Array(_)) {
            let length = array_dimensions(ctx, object)?.iter().product();
            for index in 0..length {
                let element = array_row_major_ref(ctx, object, index)?;
                if element == placeholder {
                    array_row_major_set(ctx, object, index, form)?;
                }
                pending.push(element);
            }
        } else if matches!(kind, ObjectRef::Structure(_)) {
            let length = runtime.structure_layout_size(structure_layout(ctx, object)?);
            for index in 0..length.unwrap_or(0) {
                let slot = structure_ref(ctx, object, index)?;
                if slot == placeholder {
                    structure_set(ctx, object, index, form)?;
                }
                pending.push(slot);
            }
        }
    }
    Ok(())
}
