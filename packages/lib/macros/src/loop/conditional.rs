//! `when`/`unless`/`if` conditional-clause holding and expansion, plus
//! destructuring `FOR` variables (both walk held or user-written list
//! structure the same recursive way).

use super::accumulator::expand_accumulator;
use super::clause::HeldLoopClause;
use super::held::{held_form, held_fresh_symbol, held_get, held_list, held_symbol};
use super::typed::{type_declaration, typed_placeholder};
use super::{
    AccumulatorKind, ConditionalKind, ObjectError, Result, Runtime, ThreadContext, Word,
    string_length, string_ref, symbol_name,
};

/// The upper-cased print name of `word`, or `None` if it is not a symbol.
fn word_upper_name(ctx: &ThreadContext, word: Word) -> Option<String> {
    let name = symbol_name(ctx, word).ok()?;
    let length = string_length(ctx, name).ok()?;
    (0..length)
        .map(|index| string_ref(ctx, name, index))
        .collect::<std::result::Result<String, _>>()
        .ok()
        .map(|text| text.to_ascii_uppercase())
}

/// Find a symbol named `IT` anywhere in `word` (which may be an arbitrary,
/// possibly nested, list form), returning the exact symbol object the user
/// wrote so a generated `it` binding shares its identity: `it` is only
/// visible where the user's own occurrence resolves to the same interned
/// symbol (its home package), not to any package's `IT`.
pub(super) fn find_it_word(ctx: &ThreadContext, word: Word) -> Result<Option<Word>> {
    if word.is_cons() {
        let mut cursor = word;
        loop {
            if !cursor.is_cons() {
                return if cursor == Word::NIL {
                    Ok(None)
                } else {
                    find_it_word(ctx, cursor)
                };
            }
            let head = ncl_object::car(ctx, cursor)?;
            if let Some(found) = find_it_word(ctx, head)? {
                return Ok(Some(found));
            }
            cursor = ncl_object::cdr(ctx, cursor)?;
        }
    }
    Ok(if word_upper_name(ctx, word).as_deref() == Some("IT") {
        Some(word)
    } else {
        None
    })
}

/// Destructure a `d-var-spec` tree against the already-bound value at `source`.
/// Each leaf binding uses nil or a type placeholder as its initial value, and
/// its assignment is appended to `body` in left-to-right order.
#[expect(
    clippy::too_many_arguments,
    reason = "destructuring lowers one pattern while threading its binding and body output state"
)]
fn destructure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    pattern: Word,
    source: usize,
    nil_index: usize,
    type_spec: Option<usize>,
    bindings: &mut Vec<usize>,
    body: &mut Vec<usize>,
    declarations: &mut Vec<usize>,
) -> Result<()> {
    if pattern == Word::NIL {
        return Ok(());
    }
    if pattern.is_cons() {
        // The first element and the remaining sub-pattern must survive the
        // allocating `held_form` calls below; push them onto `held`
        // immediately so they are refreshed the same way every other
        // GC-managed word this module carries is, then read them back rather
        // than keeping the pre-call `Word`s alive raw.
        let first_pattern_index = held.len();
        held.push(ncl_object::car(ctx, pattern)?);
        let rest_pattern_index = held.len();
        held.push(ncl_object::cdr(ctx, pattern)?);
        let (first_type, rest_type) = if let Some(spec) = type_spec {
            let word = held_get(held, spec)?;
            if word.is_cons() {
                let first = held.len();
                held.push(ncl_object::car(ctx, word)?);
                let rest = held.len();
                held.push(ncl_object::cdr(ctx, word)?);
                (Some(first), Some(rest))
            } else {
                (type_spec, type_spec)
            }
        } else {
            (None, None)
        };
        let first_source = held_form(ctx, runtime, held, "CAR", &[source])?;
        let first_pattern = held_get(held, first_pattern_index)?;
        destructure(
            ctx,
            runtime,
            held,
            first_pattern,
            first_source,
            nil_index,
            first_type,
            bindings,
            body,
            declarations,
        )?;
        let rest_pattern = held_get(held, rest_pattern_index)?;
        if rest_pattern != Word::NIL {
            let rest_source = held_form(ctx, runtime, held, "CDR", &[source])?;
            let rest_pattern = held_get(held, rest_pattern_index)?;
            destructure(
                ctx,
                runtime,
                held,
                rest_pattern,
                rest_source,
                nil_index,
                rest_type,
                bindings,
                body,
                declarations,
            )?;
        }
        return Ok(());
    }
    symbol_name(ctx, pattern)?;
    let pattern_index = held.len();
    held.push(pattern);
    let initial = if let Some(spec) = type_spec {
        declarations.push(type_declaration(ctx, runtime, held, spec, pattern_index)?);
        typed_placeholder(ctx, runtime, held, spec)?
    } else {
        nil_index
    };
    bindings.push(held_list(ctx, runtime, held, &[pattern_index, initial])?);
    body.push(held_form(
        ctx,
        runtime,
        held,
        "SETQ",
        &[pattern_index, source],
    )?);
    Ok(())
}

/// Bind a `for`-clause variable, which may be a plain symbol or a
/// destructuring pattern, to `current` for this iteration.
#[expect(
    clippy::too_many_arguments,
    reason = "FOR-variable lowering threads the current value and generated binding lists through one clause"
)]
pub(super) fn bind_for_variable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    variable: usize,
    current: usize,
    nil_index: usize,
    type_spec: Option<usize>,
    bindings: &mut Vec<usize>,
    body: &mut Vec<usize>,
    declarations: &mut Vec<usize>,
) -> Result<()> {
    let variable_word = held_get(held, variable)?;
    if variable_word == Word::NIL {
        Ok(())
    } else if variable_word.is_cons() {
        destructure(
            ctx,
            runtime,
            held,
            variable_word,
            current,
            nil_index,
            type_spec,
            bindings,
            body,
            declarations,
        )
    } else {
        symbol_name(ctx, variable_word)?;
        bindings.push(held_list(ctx, runtime, held, &[variable, nil_index])?);
        body.push(held_form(ctx, runtime, held, "SETQ", &[variable, current])?);
        Ok(())
    }
}

pub(super) struct EqualsPatternState<'a> {
    pub bindings: &'a mut Vec<usize>,
    pub initial_settings: &'a mut Vec<usize>,
    pub updates: &'a mut Vec<usize>,
    pub update_forms: &'a mut Vec<usize>,
    pub parallel_assignments: &'a mut Vec<usize>,
    pub declarations: &'a mut Vec<usize>,
    pub in_place: Option<&'a mut Vec<usize>>,
}

/// Assign a `FOR =` variable at its clause position on every iteration, which
/// is how a clause written after `WHILE` or `UNTIL` steps.
pub(super) fn step_in_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, init, next, nil, has_then): (usize, usize, usize, usize, bool),
    (bindings, body): (&mut Vec<usize>, &mut Vec<usize>),
) -> Result<()> {
    if has_then {
        let first = held_fresh_symbol(ctx, runtime, held)?;
        let truth = held_symbol(ctx, runtime, held, "T")?;
        bindings.push(held_list(ctx, runtime, held, &[first, truth])?);
        let value = held_form(ctx, runtime, held, "IF", &[first, init, next])?;
        body.push(held_form(ctx, runtime, held, "SETQ", &[variable, value])?);
        body.push(held_form(ctx, runtime, held, "SETQ", &[first, nil])?);
    } else {
        body.push(held_form(ctx, runtime, held, "SETQ", &[variable, init])?);
    }
    Ok(())
}

pub(super) fn expand_equals_pattern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, type_spec, init, next, nil, parallel): (
        usize,
        Option<usize>,
        usize,
        usize,
        usize,
        bool,
    ),
    has_then: bool,
    state: &mut EqualsPatternState<'_>,
) -> Result<()> {
    let value = held_fresh_symbol(ctx, runtime, held)?;
    state
        .bindings
        .push(held_list(ctx, runtime, held, &[value, nil])?);
    let mut assignments = Vec::new();
    bind_for_variable(
        ctx,
        runtime,
        held,
        variable,
        value,
        nil,
        type_spec,
        state.bindings,
        &mut assignments,
        state.declarations,
    )?;
    if let Some(body) = state.in_place.as_deref_mut() {
        step_in_place(
            ctx,
            runtime,
            held,
            (value, init, next, nil, has_then),
            (state.bindings, body),
        )?;
        body.extend(assignments);
        return Ok(());
    }
    state
        .initial_settings
        .push(held_form(ctx, runtime, held, "SETQ", &[value, init])?);
    state.initial_settings.extend(assignments.iter().copied());
    state.updates.extend([value, next]);
    if parallel {
        state.parallel_assignments.extend(assignments);
    } else {
        state
            .update_forms
            .push(held_form(ctx, runtime, held, "SETQ", state.updates)?);
        state.updates.clear();
        state.update_forms.extend(assignments);
    }
    Ok(())
}

/// Expand one of the clause kinds allowed inside a `when`/`unless`/`if`
/// selectable-clause list (`do`, `return`, an accumulation clause, or a
/// nested conditional), appending the forms it produces to `body`. Also used
/// to expand the top-level loop body's `do`/`return`/accumulation/conditional
/// clauses, so the two paths stay in sync.
#[expect(
    clippy::too_many_arguments,
    reason = "selectable LOOP clauses share held variables and output buffers across clause variants"
)]
pub(super) fn expand_selectable_clause(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    clause: &HeldLoopClause,
    name: Option<usize>,
    nil: usize,
    it: Option<usize>,
    bindings: &mut Vec<usize>,
    body: &mut Vec<usize>,
    initialized_accumulators: &mut Vec<usize>,
    result: &mut usize,
    result_kind: &mut Option<AccumulatorKind>,
) -> Result<()> {
    match *clause {
        HeldLoopClause::Do(ref forms) => body.extend(forms.iter().copied()),
        HeldLoopClause::Return(value) => {
            let target = name.unwrap_or(nil);
            body.push(held_form(
                ctx,
                runtime,
                held,
                "RETURN-FROM",
                &[target, value],
            )?);
        }
        HeldLoopClause::Thereis(form) => {
            let value = held_fresh_symbol(ctx, runtime, held)?;
            bindings.push(held_list(ctx, runtime, held, &[value, nil])?);
            body.push(held_form(ctx, runtime, held, "SETQ", &[value, form])?);
            let target = name.unwrap_or(nil);
            let return_from = held_form(ctx, runtime, held, "RETURN-FROM", &[target, value])?;
            body.push(held_form(
                ctx,
                runtime,
                held,
                "WHEN",
                &[value, return_from],
            )?);
            *result = nil;
            *result_kind = None;
        }
        HeldLoopClause::Accumulate {
            kind,
            form: value,
            variable,
        } => {
            let (accumulator, kind) = expand_accumulator(
                ctx,
                runtime,
                held,
                kind,
                value,
                variable,
                bindings,
                body,
                initialized_accumulators,
            )?;
            *result = accumulator;
            *result_kind = Some(kind);
        }
        HeldLoopClause::Conditional {
            kind,
            test,
            ref then,
            ref otherwise,
        } => {
            expand_conditional(
                ctx,
                runtime,
                held,
                kind,
                test,
                then,
                otherwise,
                name,
                nil,
                it,
                bindings,
                body,
                initialized_accumulators,
                result,
                result_kind,
            )?;
        }
        // check-added-lines: allow(wildcard) only selectable clauses reach here.
        _ => return Err(ObjectError::TypeError),
    }
    Ok(())
}

/// Expand a `when`/`unless`/`if` clause into a single `(let ((it test)) (if
/// <it-or-not-it> then-progn else-progn))` form, pushed onto `body`. `it` is
/// bound to whichever symbol the user's own loop form used to spell `IT`
/// (see [`find_it_word`]): a real lexical binding, not a gensym, so
/// `then`/`otherwise` forms written with that symbol observe the test's
/// value, per ANSI CL 6.1.3. Falls back to a `COMMON-LISP::IT` binding when
/// the loop form never mentions `it` (the binding is then simply unused).
#[expect(
    clippy::too_many_arguments,
    reason = "conditional lowering carries test, branch clauses, names, and generated bindings as separate state"
)]
fn expand_conditional(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    kind: ConditionalKind,
    test: usize,
    then: &[HeldLoopClause],
    otherwise: &[HeldLoopClause],
    name: Option<usize>,
    nil: usize,
    it: Option<usize>,
    bindings: &mut Vec<usize>,
    body: &mut Vec<usize>,
    initialized_accumulators: &mut Vec<usize>,
    result: &mut usize,
    result_kind: &mut Option<AccumulatorKind>,
) -> Result<()> {
    let it = match it {
        Some(it) => it,
        None => held_symbol(ctx, runtime, held, "IT")?,
    };
    let it_binding = held_list(ctx, runtime, held, &[it, test])?;
    let it_bindings = held_list(ctx, runtime, held, &[it_binding])?;

    let mut then_body = Vec::new();
    for clause in then {
        expand_selectable_clause(
            ctx,
            runtime,
            held,
            clause,
            name,
            nil,
            Some(it),
            bindings,
            &mut then_body,
            initialized_accumulators,
            result,
            result_kind,
        )?;
    }
    let then_progn = held_form(ctx, runtime, held, "PROGN", &then_body)?;

    let else_progn = if otherwise.is_empty() {
        nil
    } else {
        let mut else_body = Vec::new();
        for clause in otherwise {
            expand_selectable_clause(
                ctx,
                runtime,
                held,
                clause,
                name,
                nil,
                Some(it),
                bindings,
                &mut else_body,
                initialized_accumulators,
                result,
                result_kind,
            )?;
        }
        held_form(ctx, runtime, held, "PROGN", &else_body)?
    };

    let condition = match kind {
        ConditionalKind::When | ConditionalKind::If => it,
        ConditionalKind::Unless => held_form(ctx, runtime, held, "NOT", &[it])?,
    };
    let if_form = held_form(
        ctx,
        runtime,
        held,
        "IF",
        &[condition, then_progn, else_progn],
    )?;
    let let_form = held_form(ctx, runtime, held, "LET", &[it_bindings, if_form])?;
    body.push(let_form);
    Ok(())
}
