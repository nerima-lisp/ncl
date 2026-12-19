use super::clause::WithVariable;
use super::conditional::bind_for_variable;
use super::hash::wrap_hash_iteration;
use super::held::{
    expand_body, form, held_form, held_fresh_symbol, held_get, held_list, held_symbol,
};
use super::typed::{type_declaration, typed_placeholder};
use super::{
    AccumulatorKind, HashIterationKind, LimitDirection, PackageIterationKind, Result, Runtime,
    StepDirection, ThreadContext, Word,
};

pub(super) struct PackageState<'a> {
    pub bindings: &'a mut Vec<usize>,
    pub tests: &'a mut Vec<usize>,
    pub initial_settings: &'a mut Vec<usize>,
    pub updates: &'a mut Vec<usize>,
    pub declarations: &'a mut Vec<usize>,
}

pub(super) fn expand_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, type_spec, kind, package, nil): (
        usize,
        Option<usize>,
        PackageIterationKind,
        Option<usize>,
        usize,
    ),
    state: &mut PackageState<'_>,
) -> Result<()> {
    let package = if let Some(package) = package {
        package
    } else {
        held_symbol(ctx, runtime, held, "COMMON-LISP::*PACKAGE*")?
    };
    let mode = held_symbol(
        ctx,
        runtime,
        held,
        match kind {
            PackageIterationKind::Symbols => "KEYWORD::SYMBOLS",
            PackageIterationKind::PresentSymbols => "KEYWORD::PRESENT",
            PackageIterationKind::ExternalSymbols => "KEYWORD::EXTERNAL",
        },
    )?;
    let sequence = held_form(
        ctx,
        runtime,
        held,
        "NCL-EXT::%PACKAGE-ITERATION-SYMBOLS",
        &[mode, package],
    )?;
    let cursor = held_fresh_symbol(ctx, runtime, held)?;
    let initial_value = if let Some(type_spec) = type_spec {
        typed_placeholder(ctx, runtime, held, type_spec)?
    } else {
        nil
    };
    state
        .bindings
        .push(held_list(ctx, runtime, held, &[cursor, sequence])?);
    state
        .tests
        .push(held_form(ctx, runtime, held, "ENDP", &[cursor])?);
    let current = held_form(ctx, runtime, held, "CAR", &[cursor])?;
    state
        .bindings
        .push(held_list(ctx, runtime, held, &[variable, initial_value])?);
    state
        .initial_settings
        .push(held_form(ctx, runtime, held, "SETQ", &[variable, current])?);
    let next = held_form(ctx, runtime, held, "CDR", &[cursor])?;
    state.updates.extend([cursor, next, variable, current]);
    if let Some(type_spec) = type_spec {
        state
            .declarations
            .push(type_declaration(ctx, runtime, held, type_spec, variable)?);
    }
    Ok(())
}

type ArithmeticSpec = (
    usize,
    Option<usize>,
    Option<StepDirection>,
    Option<(LimitDirection, usize)>,
);

pub(super) fn expand_with_pattern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, type_spec, init, nil, has_init): (WithVariable, Option<usize>, usize, usize, bool),
    (bindings, settings, declarations): (&mut Vec<usize>, &mut Vec<usize>, &mut Vec<usize>),
) -> Result<()> {
    let variable = match variable {
        WithVariable::Simple(variable) => {
            let initial = if has_init {
                init
            } else if let Some(spec) = type_spec {
                typed_placeholder(ctx, runtime, held, spec)?
            } else {
                init
            };
            bindings.push(held_list(ctx, runtime, held, &[variable, initial])?);
            if let Some(spec) = type_spec {
                declarations.push(type_declaration(ctx, runtime, held, spec, variable)?);
            }
            return Ok(());
        }
        WithVariable::Pattern(variable) => variable,
    };
    let value = held_fresh_symbol(ctx, runtime, held)?;
    bindings.push(held_list(ctx, runtime, held, &[value, init])?);
    let mut assignments = Vec::new();
    bind_for_variable(
        ctx,
        runtime,
        held,
        variable,
        value,
        nil,
        type_spec,
        bindings,
        &mut assignments,
        declarations,
    )?;
    if has_init {
        settings.extend(assignments);
    }
    Ok(())
}

pub(super) fn arithmetic_step(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (variable, step, direction, limit): ArithmeticSpec,
) -> Result<(usize, Option<usize>)> {
    let mut step = step;
    let step = *step.get_or_insert_with(|| {
        let index = held.len();
        held.push(Word::fixnum(
            if matches!(direction, Some(StepDirection::DownFrom)) {
                -1
            } else {
                1
            },
        ));
        index
    });
    let down = matches!(direction, Some(StepDirection::DownFrom))
        || matches!(
            limit.map(|(kind, _)| kind),
            Some(LimitDirection::DownTo | LimitDirection::Above)
        );
    let update = held_form(
        ctx,
        runtime,
        held,
        if down { "-" } else { "+" },
        &[variable, step],
    )?;
    let test = limit
        .map(|(kind, value)| {
            let operator = if down {
                if matches!(kind, LimitDirection::Above) {
                    "<="
                } else {
                    "<"
                }
            } else if matches!(kind, LimitDirection::Below) {
                ">="
            } else {
                ">"
            };
            held_form(ctx, runtime, held, operator, &[variable, value])
        })
        .transpose()?;
    Ok((update, test))
}

type HashIteration = (
    usize,
    HashIterationKind,
    usize,
    Option<(HashIterationKind, usize)>,
    Option<usize>,
);

pub(super) fn parallel_prelude(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    first: usize,
    nil: usize,
    prelude: &[usize],
) -> Result<(usize, usize)> {
    let subsequent = held_form(ctx, runtime, held, "PROGN", prelude)?;
    let clear = held_form(ctx, runtime, held, "SETQ", &[first, nil])?;
    let initial = held_form(ctx, runtime, held, "WHEN", &[first, subsequent, clear])?;
    Ok((initial, subsequent))
}

pub(super) fn ordered_prelude(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    tests: &mut Vec<usize>,
    body: &mut Vec<usize>,
    (test_start, body_start, end): (usize, usize, usize),
) -> Result<Vec<usize>> {
    let clause_tests = tests.split_off(test_start);
    let clause_body = body.split_off(body_start);
    let mut prelude = Vec::new();
    for test in clause_tests {
        let go_end = held_form(ctx, runtime, held, "GO", &[end])?;
        prelude.push(held_form(ctx, runtime, held, "WHEN", &[test, go_end])?);
    }
    prelude.extend(clause_body);
    Ok(prelude)
}

pub(super) struct Finish {
    pub name: Option<usize>,
    pub scope_boundaries: Vec<(usize, usize, usize)>,
    pub bindings: Vec<usize>,
    pub updates: Vec<usize>,
    pub update_forms: Vec<usize>,
    pub initial_settings: Vec<usize>,
    pub tests: Vec<usize>,
    pub body: Vec<usize>,
    pub type_declarations: Vec<usize>,
    pub initially: Vec<usize>,
    pub finally: Vec<usize>,
    pub nil: usize,
    pub result: usize,
    pub result_kind: Option<AccumulatorKind>,
    pub hash_iteration: Option<HashIteration>,
    pub has_iteration_driver: bool,
    pub start: usize,
    pub end: usize,
}

pub(super) fn finish(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut held: Vec<Word>,
    state: Finish,
) -> Result {
    let Finish {
        name,
        scope_boundaries,
        bindings,
        updates,
        update_forms,
        initial_settings,
        tests,
        body,
        type_declarations,
        initially,
        finally,
        nil,
        result,
        result_kind,
        hash_iteration,
        has_iteration_driver,
        start,
        end,
    } = state;
    let body = expand_body(ctx, runtime, &mut held, &body, end)?;
    let loop_body = if hash_iteration.is_some() && !has_iteration_driver {
        let mut tagbody = vec![start];
        if !tests.is_empty() {
            let test = held_form(ctx, runtime, &mut held, "OR", &tests)?;
            let go_end = held_form(ctx, runtime, &mut held, "GO", &[end])?;
            tagbody.push(held_form(ctx, runtime, &mut held, "WHEN", &[test, go_end])?);
        }
        tagbody.extend(body);
        tagbody.push(end);
        held_form(ctx, runtime, &mut held, "TAGBODY", &tagbody)?
    } else {
        let stop = if tests.is_empty() {
            let index = held.len();
            held.push(Word::NIL);
            index
        } else {
            let test = held_form(ctx, runtime, &mut held, "OR", &tests)?;
            let go_end = held_form(ctx, runtime, &mut held, "GO", &[end])?;
            held_form(ctx, runtime, &mut held, "WHEN", &[test, go_end])?
        };
        let mut tagbody = vec![start, stop];
        tagbody.extend(body);
        tagbody.extend(update_forms);
        if !updates.is_empty() {
            tagbody.push(held_form(ctx, runtime, &mut held, "SETQ", &updates)?);
        }
        tagbody.push(held_form(ctx, runtime, &mut held, "GO", &[start])?);
        tagbody.push(end);
        held_form(ctx, runtime, &mut held, "TAGBODY", &tagbody)?
    };
    let loop_body = if let Some(iteration) = hash_iteration {
        wrap_hash_iteration(ctx, runtime, &mut held, iteration, loop_body)?
    } else {
        loop_body
    };
    let value = if matches!(result_kind, Some(AccumulatorKind::Collect)) {
        held_form(ctx, runtime, &mut held, "NREVERSE", &[result])?
    } else {
        result
    };
    let mut block_body = if scope_boundaries.is_empty() {
        initial_settings.clone()
    } else {
        Vec::new()
    };
    block_body.extend(initially);
    block_body.push(loop_body);
    block_body.extend(finally);
    block_body.push(value);
    let block_progn = held_form(ctx, runtime, &mut held, "PROGN", &block_body)?;
    wrap_bindings(
        ctx,
        runtime,
        held,
        block_progn,
        BindingScopes {
            name,
            nil,
            scope_boundaries,
            bindings,
            initial_settings,
            type_declarations,
        },
    )
}

struct BindingScopes {
    name: Option<usize>,
    nil: usize,
    scope_boundaries: Vec<(usize, usize, usize)>,
    bindings: Vec<usize>,
    initial_settings: Vec<usize>,
    type_declarations: Vec<usize>,
}

fn wrap_bindings(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut held: Vec<Word>,
    block_progn: usize,
    scopes: BindingScopes,
) -> Result {
    let BindingScopes {
        name,
        nil,
        mut scope_boundaries,
        bindings,
        initial_settings,
        type_declarations,
    } = scopes;
    if !scope_boundaries.is_empty() {
        scope_boundaries.insert(0, (0, 0, 0));
        scope_boundaries.push((
            bindings.len(),
            initial_settings.len(),
            type_declarations.len(),
        ));
        let mut nested = block_progn;
        for (
            &(binding_start, setting_start, declaration_start),
            &(binding_end, setting_end, declaration_end),
        ) in scope_boundaries
            .iter()
            .zip(scope_boundaries.iter().skip(1))
            .rev()
        {
            let scope_bindings = bindings
                .iter()
                .copied()
                .skip(binding_start)
                .take(binding_end - binding_start)
                .collect::<Vec<_>>();
            let binding_list = held_list(ctx, runtime, &mut held, &scope_bindings)?;
            let mut let_body = vec![binding_list];
            let_body.extend(
                type_declarations
                    .iter()
                    .copied()
                    .skip(declaration_start)
                    .take(declaration_end - declaration_start),
            );
            let_body.extend(
                initial_settings
                    .iter()
                    .copied()
                    .skip(setting_start)
                    .take(setting_end - setting_start),
            );
            let_body.push(nested);
            nested = held_form(ctx, runtime, &mut held, "LET", &let_body)?;
        }
        let block = held_form(
            ctx,
            runtime,
            &mut held,
            "BLOCK",
            &[name.unwrap_or(nil), nested],
        )?;
        return held_get(&held, block);
    }
    let block = held_form(
        ctx,
        runtime,
        &mut held,
        "BLOCK",
        &[name.unwrap_or(nil), block_progn],
    )?;
    let binding_list = held_list(ctx, runtime, &mut held, &bindings)?;
    let mut let_body = vec![binding_list];
    let_body.extend(type_declarations);
    let_body.push(block);
    let expansion = held_form(ctx, runtime, &mut held, "LET", &let_body)?;
    held_get(&held, expansion)
}

pub(super) fn expand_simple_loop(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    body: &[Word],
) -> Result {
    ncl_object::with_roots(ctx, body, |ctx, rooted_body| {
        let mut start = super::fresh_symbol(ctx, runtime)?;
        ncl_object::with_root(ctx, &mut start, |ctx, start| {
            let go = form(ctx, runtime, "GO", &[*start])?;
            let mut tagbody = Vec::with_capacity(rooted_body.len() + 2);
            tagbody.push(*start);
            tagbody.extend(rooted_body.iter().map(|word| **word));
            tagbody.push(go);
            let tagbody = form(ctx, runtime, "TAGBODY", &tagbody)?;
            form(ctx, runtime, "BLOCK", &[Word::NIL, tagbody])
        })
    })
}
