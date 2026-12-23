//! `FOR var = init [THEN next]` expansion, including destructuring variables.

use super::conditional::bind_for_variable;
use super::held::{held_form, held_fresh_symbol, held_get, held_list, held_symbol};
use super::typed::{type_declaration, typed_placeholder};
use super::{ObjectError, Result, Runtime, ThreadContext, Word};

pub(super) fn expand_equals(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, type_spec, init, then, nil, parallel): (
        usize,
        Option<usize>,
        usize,
        Option<usize>,
        usize,
        bool,
    ),
    state: &mut EqualsPatternState<'_>,
) -> Result<()> {
    let next = then.unwrap_or(init);
    let init = if parallel {
        let temporary = held_fresh_symbol(ctx, runtime, held)?;
        state
            .bindings
            .push(held_list(ctx, runtime, held, &[temporary, init])?);
        temporary
    } else {
        init
    };
    if held_get(held, variable)?.is_cons() || held_get(held, variable)? == Word::NIL {
        expand_equals_pattern(
            ctx,
            runtime,
            held,
            (variable, type_spec, init, next, nil, parallel),
            then.is_some(),
            state,
        )?;
    } else {
        let initial_value = if let Some(type_spec) = type_spec {
            typed_placeholder(ctx, runtime, held, type_spec)?
        } else {
            nil
        };
        state
            .bindings
            .push(held_list(ctx, runtime, held, &[variable, initial_value])?);
        if let Some(type_spec) = type_spec {
            state
                .declarations
                .push(type_declaration(ctx, runtime, held, type_spec, variable)?);
        }
        if let Some(body) = state.in_place.as_deref_mut() {
            step_in_place(
                ctx,
                runtime,
                held,
                (variable, init, next, nil, then.is_some()),
                (state.bindings, body),
            )?;
        } else {
            state
                .initial_settings
                .push(held_form(ctx, runtime, held, "SETQ", &[variable, init])?);
            state.updates.extend([variable, next]);
        }
    }
    Ok(())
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
fn step_in_place(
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

fn expand_equals_pattern(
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
