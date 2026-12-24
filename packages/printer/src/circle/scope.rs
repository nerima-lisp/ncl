//! Circle labels that the print operations inside one logical block share.
//!
//! The body of a logical block runs Lisp code, which can move objects, so the
//! labelled objects are held by root instead of by address.

use std::cell::RefCell;

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};

use super::{CircleLabel, labelable, shared_objects};
use crate::PrintOptions;

#[derive(Debug)]
struct Labelled {
    object: HeapRootedWord,
    emitted: bool,
}

thread_local! {
    static LABELS: RefCell<Option<Vec<Labelled>>> = const { RefCell::new(None) };
}

/// The extent in which logical blocks share their `*print-circle*` labels.
///
/// The scope that the outermost block opens owns the labels and forgets them
/// when it is dropped.
#[derive(Debug)]
pub struct CircleScope {
    owner: bool,
}

impl CircleScope {
    /// Enter a logical block over `object` and return the label to write in
    /// front of the block. A [`CircleLabel::Reference`] replaces the block.
    ///
    /// Without `*print-circle*` there is no label.
    ///
    /// # Errors
    ///
    /// Returns an [`ObjectError`] when a labelled object cannot be rooted.
    pub fn enter(
        ctx: &ThreadContext,
        runtime: &Runtime,
        object: Word,
        options: &PrintOptions,
    ) -> Result<(Self, Option<CircleLabel>), ObjectError> {
        if !options.circle() {
            return Ok((Self { owner: false }, None));
        }
        let scope = Self {
            owner: LABELS.with(|labels| {
                let mut labels = labels.borrow_mut();
                let owner = labels.is_none();
                labels.get_or_insert_default();
                owner
            }),
        };
        extend(ctx, runtime, object, options)?;
        Ok((scope, take_label(object)))
    }
}

impl Drop for CircleScope {
    fn drop(&mut self) {
        if self.owner {
            drop(LABELS.with(|labels| labels.borrow_mut().take()));
        }
    }
}

/// The extent of output that is not part of the enclosing logical block.
///
/// The string that `PRIN1-TO-STRING` makes in the body of a block is such
/// output. The labels of the block are out of sight until this is dropped.
#[derive(Debug)]
pub struct IndependentOutput {
    labels: Option<Vec<Labelled>>,
}

impl IndependentOutput {
    /// Set the labels of the enclosing logical block aside, unless `stream`
    /// collects the output of a block. Output without a stream is a new string.
    #[must_use]
    pub fn enter(stream: Option<Word>) -> Option<Self> {
        if stream.is_some_and(crate::pretty::collects_block) {
            return None;
        }
        Some(Self {
            labels: LABELS.with(|labels| labels.borrow_mut().take()),
        })
    }
}

impl Drop for IndependentOutput {
    fn drop(&mut self) {
        LABELS.with(|labels| *labels.borrow_mut() = self.labels.take());
    }
}

/// Whether a logical block shares its labels with the current print operation.
pub fn is_active() -> bool {
    LABELS.with(|labels| labels.borrow().is_some())
}

/// Return whether `object` carries a label in the enclosing logical block.
#[must_use]
pub fn has_circle_label(ctx: &ThreadContext, object: Word) -> bool {
    labelable(ctx, object)
        && LABELS.with(|labels| {
            labels
                .borrow()
                .iter()
                .flatten()
                .any(|labelled| labelled.object.get() == object)
        })
}

/// Label the objects shared inside `root` that have no label yet.
pub fn extend(
    ctx: &ThreadContext,
    runtime: &Runtime,
    root: Word,
    options: &PrintOptions,
) -> Result<(), ObjectError> {
    let known = addresses()
        .into_iter()
        .map(|(address, _)| address)
        .collect();
    for object in shared_objects(ctx, runtime, root, &options.effective(), &known) {
        if has_circle_label(ctx, object) {
            continue;
        }
        let object = HeapRootedWord::new(ctx, object)?;
        LABELS.with(|labels| {
            if let Some(labels) = labels.borrow_mut().as_mut() {
                labels.push(Labelled {
                    object,
                    emitted: false,
                });
            }
        });
    }
    Ok(())
}

/// The current address of each labelled object and whether its definition is
/// already written, in label order.
pub fn addresses() -> Vec<(usize, bool)> {
    LABELS.with(|labels| {
        labels
            .borrow()
            .iter()
            .flatten()
            .map(|labelled| (labelled.object.get().address(), labelled.emitted))
            .collect()
    })
}

/// Mark the objects whose definition a print operation wrote.
pub fn mark_emitted(is_emitted: impl Fn(usize) -> bool) {
    LABELS.with(|labels| {
        for labelled in labels.borrow_mut().iter_mut().flatten() {
            labelled.emitted |= is_emitted(labelled.object.get().address());
        }
    });
}

fn take_label(object: Word) -> Option<CircleLabel> {
    LABELS.with(|labels| {
        labels
            .borrow_mut()
            .iter_mut()
            .flatten()
            .enumerate()
            .find(|(_, labelled)| labelled.object.get() == object)
            .map(|(index, labelled)| {
                if std::mem::replace(&mut labelled.emitted, true) {
                    CircleLabel::Reference(index + 1)
                } else {
                    CircleLabel::Definition(index + 1)
                }
            })
    })
}
