//! Shared-structure detection for `*print-circle*`.

use std::collections::{HashMap, HashSet};

use ncl_arrays::array_row_major_ref;
use ncl_object::{
    ObjectError, ObjectRef, ThreadContext, Word, array_dimensions, car, cdr, classify_object,
    simple_vector_length, simple_vector_ref, specialized_array_ref, symbol_package,
};

use crate::options::{CircleSharingMode, NonNegative, PrintOptions};

pub mod scope;

/// The largest specialized array the length probe will walk.
const MAX_PROBE: usize = 1_000_000;

/// A label the pre-scan assigned to a shared object.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CircleLabel {
    /// The first occurrence, printed as `#n=`.
    Definition(usize),
    /// A later occurrence, printed as `#n#`.
    Reference(usize),
}

/// The labels for one print operation, keyed by object address.
#[derive(Debug, Default)]
pub struct CircleState {
    labels: HashMap<usize, usize>,
    emitted: HashSet<usize>,
}

impl CircleState {
    /// Scan `root` and label every shared object in first-visit order. Inside a
    /// logical block the labels of the block come first.
    ///
    /// When the options ask for it, only objects that lie on a cycle are
    /// labelled, matching `NCL-EXT:*PRINT-CIRCLE-NOT-SHARED*`.
    ///
    /// Printing never allocates on the Lisp heap, so the addresses recorded
    /// here stay valid until it finishes.
    pub fn scan(
        ctx: &mut ThreadContext,
        root: Word,
        options: &PrintOptions,
    ) -> Result<Self, ObjectError> {
        if scope::is_active() {
            scope::extend(ctx, root, options)?;
            let mut state = Self::default();
            for (index, (address, emitted)) in scope::addresses().into_iter().enumerate() {
                state.labels.insert(address, index + 1);
                if emitted {
                    state.emitted.insert(address);
                }
            }
            return Ok(state);
        }
        Ok(Self {
            labels: shared_objects(ctx, root, options)
                .into_iter()
                .enumerate()
                .map(|(index, object)| (object.address(), index + 1))
                .collect(),
            emitted: HashSet::new(),
        })
    }

    /// Tell the enclosing logical block which definitions are written.
    pub fn finish(&self) {
        scope::mark_emitted(|address| self.emitted.contains(&address));
    }

    /// Classify an address, or `None` when it carries no label.
    pub fn enter(&mut self, address: usize) -> Option<CircleLabel> {
        let label = *self.labels.get(&address)?;
        if self.emitted.insert(address) {
            Some(CircleLabel::Definition(label))
        } else {
            Some(CircleLabel::Reference(label))
        }
    }

    /// Whether an address carries a label.
    pub fn has_label(&self, address: usize) -> bool {
        self.labels.contains_key(&address)
    }
}

/// Whether an object is traversed and can carry a circle label.
///
/// Conses are detected through their lowtag: `classify_object` reads the
/// widetag from the first payload word, which a headerless cons does not have.
/// Characters are excluded because `Word::character` shares the `List` lowtag.
/// Structures and instances print as opaque `#<...>` forms without recursing
/// into their slots, so they cannot take part in a printed cycle. A symbol
/// without a home package is labelled because reading its name twice makes two
/// symbols (CLHS 22.1.3.3.1).
pub fn labelable(ctx: &ThreadContext, object: Word) -> bool {
    if crate::print::character_code(object).is_some() {
        return false;
    }
    object.is_cons()
        || matches!(
            classify_object(ctx, object),
            ObjectRef::SimpleVector(_) | ObjectRef::SpecializedArray(_) | ObjectRef::Array(_)
        )
        || is_homeless_symbol(ctx, object)
}

fn is_homeless_symbol(ctx: &ThreadContext, object: Word) -> bool {
    object != Word::NIL
        && object != Word::TRUE
        && matches!(classify_object(ctx, object), ObjectRef::Symbol(_))
        && symbol_package(ctx, object).is_ok_and(|package| package == Word::NIL)
}

/// The objects that printing `root` meets more than once, in the order it first
/// meets them. Elements that a length limit hides do not count.
fn shared_objects(ctx: &ThreadContext, root: Word, options: &PrintOptions) -> Vec<Word> {
    let only_cycles = matches!(options.circle_sharing_mode(), CircleSharingMode::OnlyShared);
    let mut counts = HashMap::new();
    let mut order = Vec::new();
    let mut stack = vec![(root, 0)];
    while let Some((object, position)) = stack.pop() {
        if !labelable(ctx, object) {
            continue;
        }
        let count = counts.entry(object.address()).or_insert(0usize);
        *count += 1;
        if *count > 1 {
            continue;
        }
        order.push(object);
        stack.extend(
            printed_children(ctx, object, position, options)
                .into_iter()
                .rev(),
        );
    }
    order.retain(|object| {
        counts
            .get(&object.address())
            .is_some_and(|count| *count > 1)
            && (!only_cycles || reaches_itself(ctx, *object))
    });
    order
}

/// The children that appear in the output of `object`, each with its position
/// in the list it continues. `position` is the position of `object` itself.
fn printed_children(
    ctx: &ThreadContext,
    object: Word,
    position: usize,
    options: &PrintOptions,
) -> Vec<(Word, usize)> {
    let length = options.length().map(NonNegative::get);
    let hidden = |position: usize| length.is_some_and(|length| position >= length);
    let children = children(ctx, object).into_iter();
    if object.is_cons() {
        if hidden(position) {
            return Vec::new();
        }
        return children
            .zip([0, position + 1])
            .filter(|(child, position)| !child.is_cons() || !hidden(*position) || *position == 0)
            .collect();
    }
    let is_vector = matches!(classify_object(ctx, object), ObjectRef::SimpleVector(_));
    let vector_length = options.vector_length().map(NonNegative::get);
    let limit = vector_length.or(length).filter(|_| is_vector);
    children
        .take(limit.unwrap_or(usize::MAX))
        .map(|child| (child, 0))
        .collect()
}

/// Whether `start` is reachable from one of its own children.
fn reaches_itself(ctx: &ThreadContext, start: Word) -> bool {
    let target = start.address();
    let mut seen = HashSet::new();
    let mut stack = children(ctx, start);
    while let Some(object) = stack.pop() {
        if !labelable(ctx, object) {
            continue;
        }
        let address = object.address();
        if address == target {
            return true;
        }
        if !seen.insert(address) {
            continue;
        }
        stack.extend(children(ctx, object));
    }
    false
}

/// The immediate children of a labelable object.
///
/// A cons contributes its `car` and `cdr` as two separate graph edges, so a
/// cycle through either field is counted once per reference.
fn children(ctx: &ThreadContext, object: Word) -> Vec<Word> {
    let mut out = Vec::new();
    if object.is_cons() {
        if let Ok(head) = car(ctx, object) {
            out.push(head);
        }
        if let Ok(tail) = cdr(ctx, object) {
            out.push(tail);
        }
        return out;
    }
    let classified = classify_object(ctx, object);
    if let ObjectRef::SimpleVector(vector) = classified {
        if let Ok(length) = simple_vector_length(ctx, vector) {
            for index in 0..length {
                if let Ok(value) = simple_vector_ref(ctx, vector, index) {
                    out.push(value);
                }
            }
        }
    } else if let ObjectRef::SpecializedArray(array) = classified {
        for index in 0..specialized_length(ctx, array) {
            if let Ok(value) = specialized_array_ref(ctx, array, index) {
                out.push(value);
            }
        }
    } else if let ObjectRef::Array(array) = classified
        && let Some(total) = array_total(ctx, array)
    {
        for index in 0..total {
            if let Ok(value) = array_row_major_ref(ctx, array, index) {
                out.push(value);
            }
        }
    }
    out
}

/// Probe a specialized array's length.
///
/// `ncl-object` exposes no specialized-array length accessor, so the length is
/// found by reading elements until `specialized_array_ref` reports the index is
/// past the end.
pub fn specialized_length(ctx: &ThreadContext, array: Word) -> usize {
    let mut length = 0usize;
    while length < MAX_PROBE && specialized_array_ref(ctx, array, length).is_ok() {
        length += 1;
    }
    length
}

/// The row-major element count of a non-simple array.
pub fn array_total(ctx: &ThreadContext, array: Word) -> Option<usize> {
    array_dimensions(ctx, array)
        .ok()
        .map(|dimensions| dimensions.iter().product())
}
