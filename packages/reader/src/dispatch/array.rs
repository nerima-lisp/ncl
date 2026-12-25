use std::collections::HashSet;

use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{ReadOptions, ReaderLabels, read_form};
use ncl_arrays::{
    ArrayOptions, array_has_fill_pointer_p, array_row_major_ref, array_row_major_set, fill_pointer,
    make_array, make_filled_vector,
};
use ncl_object::{
    ArrayElementType, HeapRootedWord, HeapRootedWords, ObjectRef, Runtime, ThreadContext, Word,
    car, cdr, classify_object,
};

pub(super) fn read_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
    rank: i64,
) -> Result<Word, ReadError> {
    let form =
        read_form(ctx, runtime, source, opts, rt, labels)?.ok_or(ReadError::UnexpectedEof)?;
    let form = HeapRootedWord::new(ctx, form)?;
    if crate::reader::is_read_suppressed(ctx, runtime, opts)? {
        return Ok(Word::NIL);
    }
    if !(0..8).contains(&rank) {
        return Err(ReadError::ArraySyntax);
    }
    let rank = usize::try_from(rank).map_err(|_| ReadError::ArraySyntax)?;
    let mut dimensions = vec![None; rank];
    let mut elements = HeapRootedWords::default();
    collect_array_contents(ctx, form.get(), 0, &mut dimensions, &mut elements)?;
    let dimensions = dimensions
        .into_iter()
        .map(|n| n.unwrap_or(0))
        .collect::<Vec<_>>();
    let array = if let &[length] = dimensions.as_slice() {
        make_filled_vector(ctx, runtime, ArrayElementType::T, length, Word::NIL)?
    } else {
        make_array(
            ctx,
            runtime,
            &dimensions,
            ArrayOptions {
                element_type: ArrayElementType::T,
                initial_element: Word::NIL,
                adjustable: false,
                fill_pointer: None,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?
    };
    let array = HeapRootedWord::new(ctx, array)?;
    for (index, value) in elements.iter().enumerate() {
        array_row_major_set(ctx, array.get(), index, value.get())?;
    }
    Ok(array.get())
}

fn collect_array_contents(
    ctx: &mut ThreadContext,
    value: Word,
    depth: usize,
    dimensions: &mut [Option<usize>],
    elements: &mut HeapRootedWords,
) -> Result<(), ReadError> {
    if depth == dimensions.len() {
        elements.push(ctx, value)?;
        return Ok(());
    }
    let value = HeapRootedWord::new(ctx, value)?;
    let mut children = HeapRootedWords::default();
    if value.get() == Word::NIL || value.get().is_cons() {
        let cursor = HeapRootedWord::new(ctx, value.get())?;
        let mut seen = HashSet::new();
        while cursor.get() != Word::NIL {
            if !cursor.get().is_cons() || !seen.insert(cursor.get()) {
                return Err(ReadError::ArraySyntax);
            }
            children.push(ctx, car(ctx, cursor.get())?)?;
            cursor.set(cdr(ctx, cursor.get())?);
        }
    } else {
        let dims =
            ncl_object::array_dimensions(ctx, value.get()).map_err(|_| ReadError::ArraySyntax)?;
        let [capacity] = dims.as_slice() else {
            return Err(ReadError::ArraySyntax);
        };
        // A vector's sequence contents stop at its fill pointer.
        let length = if matches!(classify_object(ctx, value.get()), ObjectRef::Array(_))
            && array_has_fill_pointer_p(ctx, value.get())?
        {
            fill_pointer(ctx, value.get())?
        } else {
            *capacity
        };
        for index in 0..length {
            children.push(ctx, array_row_major_ref(ctx, value.get(), index)?)?;
        }
    }
    let length = children.iter().count();
    let dimension = dimensions.get_mut(depth).ok_or(ReadError::ArraySyntax)?;
    if dimension.is_some_and(|previous| previous != length) {
        return Err(ReadError::ArraySyntax);
    }
    *dimension = Some(length);
    for child in children.iter() {
        collect_array_contents(ctx, child.get(), depth + 1, dimensions, elements)?;
    }
    Ok(())
}
