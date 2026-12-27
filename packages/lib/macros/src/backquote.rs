//! Backquote (quasiquote) expansion, per CLHS 2.4.6.
use crate::{elements, list, symbol};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word, car, cdr,
    classify_object, simple_vector_length, simple_vector_ref,
};

type Result<T = usize> = std::result::Result<T, ObjectError>;

/// Every intermediate value lives in `held`, a vector rooted afresh before
/// each allocation (mirroring `iteration.rs`'s `held_form`), so a form built
/// deep in the recursion cannot be invalidated by garbage collection
/// triggered later in the same expansion.
fn held_get(held: &[Word], index: usize) -> std::result::Result<Word, ObjectError> {
    held.get(index).copied().ok_or(ObjectError::TypeError)
}

fn held_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
) -> Result {
    let (value, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let value = symbol(ctx, runtime, name)?;
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((value, refreshed))
    })?;
    *held = refreshed;
    held.push(value);
    Ok(held.len() - 1)
}

fn held_call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
    indexes: &[usize],
) -> Result {
    let (value, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let operator = symbol(ctx, runtime, name)?;
        let args = indexes
            .iter()
            .map(|index| {
                roots
                    .get(*index)
                    .map(|root| **root)
                    .ok_or(ObjectError::TypeError)
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut values = Vec::with_capacity(args.len() + 1);
        values.push(operator);
        values.extend(args);
        let value = list(ctx, runtime, &values)?;
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((value, refreshed))
    })?;
    *held = refreshed;
    held.push(value);
    Ok(held.len() - 1)
}

/// A `(marker . arguments)` form. A marker read from source has one argument;
/// expanding an outer backquote over `,,@` or `,@,@` leaves any number.
struct MarkerForm {
    arguments: usize,
    items: Vec<usize>,
}

/// Whether `held[index]` is a proper list headed by the symbol at
/// `held[marker]`. Reads only; performs no allocation.
fn marker_form(
    ctx: &ThreadContext,
    held: &mut Vec<Word>,
    index: usize,
    marker: usize,
) -> Result<Option<MarkerForm>> {
    let word = held_get(held, index)?;
    if !word.is_cons() || car(ctx, word)? != held_get(held, marker)? {
        return Ok(None);
    }
    let arguments = cdr(ctx, word)?;
    let mut rest = arguments;
    let mut values = Vec::new();
    while rest.is_cons() {
        values.push(car(ctx, rest)?);
        rest = cdr(ctx, rest)?;
    }
    if rest != Word::NIL {
        return Ok(None);
    }
    let first = held.len();
    held.push(arguments);
    held.extend(values);
    Ok(Some(MarkerForm {
        arguments: first,
        items: (first + 1..held.len()).collect(),
    }))
}

/// The three reader-produced backquote marker symbols, resolved once.
struct Markers {
    unquote: usize,
    splice: usize,
    quasiquote: usize,
}

impl Markers {
    /// `,` and `,@`, which share every rule below the outermost level.
    fn comma_forms(&self) -> impl Iterator<Item = usize> {
        std::iter::once(self.unquote).chain(std::iter::once(self.splice))
    }
}

/// Expand one backquoted datum at nesting `depth` (starting at 1) into code
/// that, when evaluated, builds the substituted data structure.
fn qq(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
    depth: u32,
    markers: &Markers,
) -> Result {
    ctx.check_control_stack()?;
    for marker in markers.comma_forms() {
        let Some(form) = marker_form(ctx, held, index, marker)? else {
            continue;
        };
        if depth > 1 {
            let arguments = qq(ctx, runtime, held, form.arguments, depth - 1, markers)?;
            let quoted_marker = held_call(ctx, runtime, held, "QUOTE", &[marker])?;
            return held_call(ctx, runtime, held, "CONS", &[quoted_marker, arguments]);
        }
        if let [single] = form.items.as_slice() {
            // `,@` (or `,.`) is only meaningful as a list or vector element;
            // CLHS 2.4.6 treats a bare splice at this depth as an error.
            if marker == markers.splice {
                return Err(ObjectError::TypeError);
            }
            return Ok(*single);
        }
    }
    if let Some(form) = marker_form(ctx, held, index, markers.quasiquote)?
        && let [inner] = form.items.as_slice()
    {
        let reconstructed = qq(ctx, runtime, held, *inner, depth + 1, markers)?;
        let quoted_marker = held_call(ctx, runtime, held, "QUOTE", &[markers.quasiquote])?;
        return held_call(ctx, runtime, held, "LIST", &[quoted_marker, reconstructed]);
    }
    let word = held_get(held, index)?;
    match classify_object(ctx, word) {
        ObjectRef::Cons(_) => qq_list(ctx, runtime, held, index, depth, markers),
        ObjectRef::SimpleVector(_) => qq_vector(ctx, runtime, held, index, depth, markers),
        // check-added-lines: allow(wildcard) every other datum is self-evaluating and just needs quoting.
        _ => held_call(ctx, runtime, held, "QUOTE", &[index]),
    }
}

/// Expand a cons, handling `,@`/`,.` splicing at any position and the
/// dotted-tail case `(a . ,b)`, which the reader hands back as `(a unquote
/// b)` and this walk naturally resolves through the `unquote` branch of
/// [`qq`] applied to the tail.
fn qq_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
    depth: u32,
    markers: &Markers,
) -> Result {
    ctx.check_control_stack()?;
    let word = held_get(held, index)?;
    let car_word = car(ctx, word)?;
    let tail = cdr(ctx, word)?;
    held.push(car_word);
    let car_index = held.len() - 1;
    held.push(tail);
    let tail_index = held.len() - 1;
    if depth == 1 {
        if let Some(form) = marker_form(ctx, held, car_index, markers.splice)? {
            let mut operands = form.items;
            operands.push(qq(ctx, runtime, held, tail_index, depth, markers)?);
            return held_call(ctx, runtime, held, "APPEND", &operands);
        }
        if let Some(form) = marker_form(ctx, held, car_index, markers.unquote)?
            && form.items.len() != 1
        {
            let tail_code = qq(ctx, runtime, held, tail_index, depth, markers)?;
            let listed = held_call(ctx, runtime, held, "LIST", &form.items)?;
            return held_call(ctx, runtime, held, "APPEND", &[listed, tail_code]);
        }
    }
    let car_code = qq(ctx, runtime, held, car_index, depth, markers)?;
    let tail_code = qq(ctx, runtime, held, tail_index, depth, markers)?;
    held_call(ctx, runtime, held, "CONS", &[car_code, tail_code])
}

/// Expand `#(...)` by reusing the list algorithm over its elements, then
/// applying `vector` to the reconstructed list so `,@` works inside vectors.
fn qq_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
    depth: u32,
    markers: &Markers,
) -> Result {
    let word = held_get(held, index)?;
    let length = simple_vector_length(ctx, word)?;
    let mut elements_vec = Vec::with_capacity(length);
    for element_index in 0..length {
        elements_vec.push(simple_vector_ref(ctx, word, element_index)?);
    }
    let (as_list, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let as_list = list(ctx, runtime, &elements_vec)?;
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((as_list, refreshed))
    })?;
    *held = refreshed;
    held.push(as_list);
    let list_index = held.len() - 1;
    let list_code = qq(ctx, runtime, held, list_index, depth, markers)?;
    let vector_symbol = held_symbol(ctx, runtime, held, "VECTOR")?;
    let vector_function = held_call(ctx, runtime, held, "FUNCTION", &[vector_symbol])?;
    held_call(ctx, runtime, held, "APPLY", &[vector_function, list_code])
}

pub fn expand_quasiquote_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> std::result::Result<Word, ObjectError> {
    let form = args.get(0).ok_or(ObjectError::TypeError)?;
    let parts = elements(ctx, form)?;
    // check-added-lines: allow(index) slice-pattern destructuring, not indexing.
    let [_quasiquote, datum] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let mut held = vec![*datum];
    let unquote = held_symbol(ctx, runtime, &mut held, "UNQUOTE")?;
    let splice = held_symbol(ctx, runtime, &mut held, "UNQUOTE-SPLICING")?;
    let quasiquote = held_symbol(ctx, runtime, &mut held, "QUASIQUOTE")?;
    let markers = Markers {
        unquote,
        splice,
        quasiquote,
    };
    let result = qq(ctx, runtime, &mut held, 0, 1, &markers)?;
    held_get(&held, result)
}
