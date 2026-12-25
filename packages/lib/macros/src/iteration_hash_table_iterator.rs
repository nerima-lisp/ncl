use super::{Result, elements, list, symbol};
use crate::destructuring::symbol_text;
use crate::fresh_symbol;
use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_cons, symbol_name,
};

const NAME: usize = 0;
const TABLE: usize = 1;
const BODY: usize = 2;
const STATE: usize = 3;
const COLLECTED: usize = 4;
const KEY: usize = 5;
const VALUE: usize = 6;
const ENTRY: usize = 7;
const NEXT_ENTRY: usize = 8;
const FRESH_SYMBOLS: usize = 5;

#[derive(Clone, Copy)]
enum Code<'a> {
    Operator(&'a str),
    Held(usize),
    Nil,
    True,
    List(&'a [Self]),
    Dotted(&'a [Self], usize),
}

/// `(WITH-HASH-TABLE-ITERATOR (name table) . body)` expands to
///
/// ```lisp
/// (LET ((#:state (LET ((#:collected NIL))
///                  (MAPHASH (LAMBDA (#:key #:value)
///                             (SETQ #:collected (CONS (CONS #:key #:value) #:collected)))
///                           table)
///                  #:collected)))
///   (FLET ((next-entry ()
///            (IF #:state
///                (LET ((#:entry (CAR #:state)))
///                  (SETQ #:state (CDR #:state))
///                  (VALUES T (CAR #:entry) (CDR #:entry)))
///                NIL)))
///     (MACROLET ((name () '(next-entry)))
///       . body)))
/// ```
///
/// `name` is a local macro, so `MACROEXPAND` expands a call to it. Compiling a `MACROLET` expander
/// replaces an uninterned symbol quoted inside it by another one, so `next-entry` is an interned
/// symbol. Its name is unique to the expansion, because an iterator in `body` must not shadow it.
pub(super) fn expand_with_hash_table_iterator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    ncl_object::with_heap_rooted_slice(ctx, values, |ctx, values| {
        let (spec, body) = values.split_first().ok_or(ObjectError::TypeError)?;
        let spec = elements(ctx, spec.get())?;
        let [name, table] = spec.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        symbol_name(ctx, *name)?;
        let mut held = vec![
            HeapRootedWord::new(ctx, *name)?,
            HeapRootedWord::new(ctx, *table)?,
        ];
        let body = body.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
        let body = list(ctx, runtime, &body)?;
        held.push(HeapRootedWord::new(ctx, body)?);
        for _ in 0..FRESH_SYMBOLS {
            let fresh = fresh_symbol(ctx, runtime)?;
            held.push(HeapRootedWord::new(ctx, fresh)?);
        }
        let state = held.get(STATE).ok_or(ObjectError::Layout)?.get();
        let unique = symbol_text(ctx, state)?;
        let next_entry = symbol(ctx, runtime, &format!("NCL::HASH-TABLE-ITERATOR-{unique}"))?;
        held.push(HeapRootedWord::new(ctx, next_entry)?);
        build(ctx, runtime, &held, template_of_iterator())
    })
}

const fn template_of_iterator() -> Code<'static> {
    use Code::{Dotted, Held, List, Nil, Operator, True};
    const PUSH_ENTRY: Code<'static> = List(&[
        Operator("SETQ"),
        Held(COLLECTED),
        List(&[
            Operator("CONS"),
            List(&[Operator("CONS"), Held(KEY), Held(VALUE)]),
            Held(COLLECTED),
        ]),
    ]);
    const COLLECT: Code<'static> = List(&[
        Operator("LET"),
        List(&[List(&[Held(COLLECTED), Nil])]),
        List(&[
            Operator("MAPHASH"),
            List(&[
                Operator("LAMBDA"),
                List(&[Held(KEY), Held(VALUE)]),
                PUSH_ENTRY,
            ]),
            Held(TABLE),
        ]),
        Held(COLLECTED),
    ]);
    const NEXT: Code<'static> = List(&[
        Operator("IF"),
        Held(STATE),
        List(&[
            Operator("LET"),
            List(&[List(&[Held(ENTRY), List(&[Operator("CAR"), Held(STATE)])])]),
            List(&[
                Operator("SETQ"),
                Held(STATE),
                List(&[Operator("CDR"), Held(STATE)]),
            ]),
            List(&[
                Operator("VALUES"),
                True,
                List(&[Operator("CAR"), Held(ENTRY)]),
                List(&[Operator("CDR"), Held(ENTRY)]),
            ]),
        ]),
        Nil,
    ]);
    List(&[
        Operator("LET"),
        List(&[List(&[Held(STATE), COLLECT])]),
        List(&[
            Operator("FLET"),
            List(&[List(&[Held(NEXT_ENTRY), Nil, NEXT])]),
            Dotted(
                &[
                    Operator("MACROLET"),
                    List(&[List(&[
                        Held(NAME),
                        Nil,
                        List(&[Operator("QUOTE"), List(&[Held(NEXT_ENTRY)])]),
                    ])]),
                ],
                BODY,
            ),
        ]),
    ])
}

fn build(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &[HeapRootedWord],
    code: Code<'_>,
) -> Result {
    let held_word = |index: usize| {
        held.get(index)
            .map(HeapRootedWord::get)
            .ok_or(ObjectError::Layout)
    };
    let (items, mut result) = match code {
        Code::Operator(name) => return symbol(ctx, runtime, name),
        Code::Held(index) => return held_word(index),
        Code::Nil => return Ok(Word::NIL),
        Code::True => return Ok(Word::TRUE),
        Code::List(items) => (items, Word::NIL),
        Code::Dotted(items, tail) => (items, held_word(tail)?),
    };
    for item in items.iter().rev() {
        result = ncl_object::with_root(ctx, &mut result, |ctx, result| {
            let mut element = build(ctx, runtime, held, *item)?;
            ncl_object::with_root(ctx, &mut element, |ctx, element| {
                make_cons(ctx, runtime, *element, *result)
            })
        })?;
    }
    Ok(result)
}
