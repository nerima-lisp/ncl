use super::clause::HeldLoopClause;
use super::conditional::{bind_for_variable, expand_selectable_clause, find_it_word};
use super::finish::{Finish, expand_simple_loop, finish};
use super::held::{held_form, held_fresh_symbol, held_get, held_list, held_symbol};
use super::holding::hold_clauses;
use super::typed::{type_declaration, typed_numeric_placeholder, typed_placeholder};
use super::{LoopAst, ObjectError, Result, Runtime, ThreadContext, Word};

/// Expand a parsed LOOP AST into portable CL primitive forms.
#[expect(
    clippy::too_many_lines,
    reason = "LOOP expansion preserves clause order while preparing rooted forms and the final body"
)]
pub fn expand_loop_ast(ctx: &mut ThreadContext, runtime: &Runtime, ast: &LoopAst) -> Result {
    if let Some(body) = &ast.simple_body {
        return expand_simple_loop(ctx, runtime, body);
    }
    let mut held = Vec::new();
    let name = ast.name.map(|name| {
        held.push(name);
        held.len() - 1
    });
    let clauses = hold_clauses(ctx, &mut held, &ast.clauses)?;
    // Every occurrence of `it` the user wrote anywhere in the loop form is
    // the same interned symbol object (interning is idempotent), so a single
    // pass over everything already held finds it once for the whole
    // expansion; conditional clauses bind exactly this symbol (see
    // `expand_conditional`) so lexical lookup resolves the way the user
    // wrote it, regardless of the current package.
    let it_word = held
        .iter()
        .find_map(|&word| find_it_word(ctx, word).ok().flatten());
    let it = it_word.map(|word| {
        let index = held.len();
        held.push(word);
        index
    });
    let end = held_fresh_symbol(ctx, runtime, &mut held)?;
    let start = held_fresh_symbol(ctx, runtime, &mut held)?;
    let mut bindings = Vec::new();
    let mut updates = Vec::new();
    let mut update_forms = Vec::new();
    let mut parallel = false;
    let ordered_tests = clauses.iter().any(|clause| {
        matches!(
            clause,
            HeldLoopClause::ParallelStart | HeldLoopClause::EqualsThen { then: None, .. }
        )
    });
    let mut parallel_prelude = Vec::new();
    let mut parallel_assignments = Vec::new();
    let mut initial_settings = Vec::new();
    let mut scope_boundaries = Vec::new();
    let mut tests = Vec::new();
    let mut body = Vec::new();
    let mut type_declarations = Vec::new();
    let mut initially: Vec<usize> = Vec::new();
    let mut finally: Vec<usize> = Vec::new();
    let nil = held.len();
    held.push(Word::NIL);
    let mut parallel_first = nil;
    let mut result = nil;
    let mut result_kind = None;
    let mut initialized_accumulators = Vec::new();
    let mut hash_iteration = None;
    let mut has_iteration_driver = false;
    let mut follows_test = false;

    for clause in &clauses {
        let mut stepped_in_place = false;
        let test_start = tests.len();
        let body_start = body.len();
        match *clause {
            HeldLoopClause::WithEnd => {
                scope_boundaries.push((
                    bindings.len(),
                    initial_settings.len(),
                    type_declarations.len(),
                ));
            }
            HeldLoopClause::ParallelStart => {
                scope_boundaries.push((
                    bindings.len(),
                    initial_settings.len(),
                    type_declarations.len(),
                ));
                if !updates.is_empty() {
                    update_forms.push(held_form(ctx, runtime, &mut held, "SETQ", &updates)?);
                    updates.clear();
                }
                parallel = true;
                let first = held_fresh_symbol(ctx, runtime, &mut held)?;
                let truth = held_symbol(ctx, runtime, &mut held, "T")?;
                bindings.push(held_list(ctx, runtime, &mut held, &[first, truth])?);
                parallel_first = first;
            }
            HeldLoopClause::ParallelEnd => {
                if !updates.is_empty() {
                    update_forms.push(held_form(ctx, runtime, &mut held, "PSETQ", &updates)?);
                    updates.clear();
                }
                update_forms.append(&mut parallel_assignments);
                let (initial, subsequent) = super::finish::parallel_prelude(
                    ctx,
                    runtime,
                    &mut held,
                    parallel_first,
                    nil,
                    &parallel_prelude,
                )?;
                body.push(initial);
                update_forms.push(subsequent);
                parallel_prelude.clear();
                parallel = false;
                scope_boundaries.push((
                    bindings.len(),
                    initial_settings.len(),
                    type_declarations.len(),
                ));
            }
            HeldLoopClause::With {
                variable,
                type_spec,
                has_init,
                init,
            } => {
                super::finish::expand_with_pattern(
                    ctx,
                    runtime,
                    &mut held,
                    (variable, type_spec, init, nil, has_init),
                    (&mut bindings, &mut initial_settings, &mut type_declarations),
                )?;
            }
            HeldLoopClause::For {
                variable,
                type_spec,
                has_init,
                init,
                step: spec_step,
                direction,
                limit,
            } => {
                has_iteration_driver = true;
                let init = if has_init {
                    init
                } else if let Some(type_spec) = type_spec {
                    typed_numeric_placeholder(ctx, runtime, &mut held, type_spec)?
                } else {
                    init
                };
                bindings.push(held_list(ctx, runtime, &mut held, &[variable, init])?);
                if let Some(type_spec) = type_spec {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
                let (update, test) = super::finish::arithmetic_step(
                    ctx,
                    runtime,
                    &mut held,
                    (variable, spec_step, direction, limit),
                )?;
                updates.extend([variable, update]);
                if let Some(test) = test {
                    tests.push(test);
                }
            }
            HeldLoopClause::Hash {
                variable,
                type_spec,
                kind,
                table,
                using,
            } => {
                if hash_iteration.is_some() {
                    return Err(ObjectError::TypeError);
                }
                if using.is_some_and(|(_, using_variable)| {
                    held.get(using_variable) == held.get(variable)
                }) {
                    return Err(ObjectError::TypeError);
                }
                let declaration = type_spec
                    .map(|type_spec| type_declaration(ctx, runtime, &mut held, type_spec, variable))
                    .transpose()?;
                hash_iteration = Some((variable, kind, table, using, declaration));
            }
            HeldLoopClause::Package {
                variable,
                type_spec,
                kind,
                package,
            } => {
                has_iteration_driver = true;
                super::finish::expand_package(
                    ctx,
                    runtime,
                    &mut held,
                    (variable, type_spec, kind, package, nil),
                    &mut super::finish::PackageState {
                        bindings: &mut bindings,
                        tests: &mut tests,
                        initial_settings: &mut initial_settings,
                        updates: &mut updates,
                        declarations: &mut type_declarations,
                    },
                )?;
            }
            HeldLoopClause::EqualsThen {
                variable,
                type_spec,
                init,
                then,
            } => {
                has_iteration_driver = true;
                let next = then.unwrap_or(init);
                stepped_in_place = ordered_tests && follows_test && !parallel;
                let init = if parallel {
                    let temporary = held_fresh_symbol(ctx, runtime, &mut held)?;
                    bindings.push(held_list(ctx, runtime, &mut held, &[temporary, init])?);
                    temporary
                } else {
                    init
                };
                if held_get(&held, variable)?.is_cons() || held_get(&held, variable)? == Word::NIL {
                    super::conditional::expand_equals_pattern(
                        ctx,
                        runtime,
                        &mut held,
                        (variable, type_spec, init, next, nil, parallel),
                        then.is_some(),
                        &mut super::conditional::EqualsPatternState {
                            bindings: &mut bindings,
                            initial_settings: &mut initial_settings,
                            updates: &mut updates,
                            update_forms: &mut update_forms,
                            parallel_assignments: &mut parallel_assignments,
                            declarations: &mut type_declarations,
                            in_place: stepped_in_place.then_some(&mut body),
                        },
                    )?;
                } else {
                    let initial_value = if let Some(type_spec) = type_spec {
                        typed_placeholder(ctx, runtime, &mut held, type_spec)?
                    } else {
                        nil
                    };
                    bindings.push(held_list(
                        ctx,
                        runtime,
                        &mut held,
                        &[variable, initial_value],
                    )?);
                    if let Some(type_spec) = type_spec {
                        type_declarations.push(type_declaration(
                            ctx, runtime, &mut held, type_spec, variable,
                        )?);
                    }
                    if stepped_in_place {
                        super::conditional::step_in_place(
                            ctx,
                            runtime,
                            &mut held,
                            (variable, init, next, nil, then.is_some()),
                            (&mut bindings, &mut body),
                        )?;
                    } else {
                        initial_settings.push(held_form(
                            ctx,
                            runtime,
                            &mut held,
                            "SETQ",
                            &[variable, init],
                        )?);
                        updates.extend([variable, next]);
                    }
                }
            }
            HeldLoopClause::In {
                variable,
                type_spec,
                sequence,
                on,
                by,
            } => {
                has_iteration_driver = true;
                let destructuring =
                    held_get(&held, variable)?.is_cons() || held_get(&held, variable)? == Word::NIL;
                if let Some(type_spec) = type_spec.filter(|_| !destructuring) {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
                let cursor = held_fresh_symbol(ctx, runtime, &mut held)?;
                let initial_value = if let Some(type_spec) = type_spec.filter(|_| !destructuring) {
                    typed_placeholder(ctx, runtime, &mut held, type_spec)?
                } else {
                    nil
                };
                bindings.push(held_list(ctx, runtime, &mut held, &[cursor, sequence])?);
                tests.push(held_form(ctx, runtime, &mut held, "ENDP", &[cursor])?);
                let current = if on {
                    cursor
                } else {
                    held_form(ctx, runtime, &mut held, "CAR", &[cursor])?
                };
                bind_for_variable(
                    ctx,
                    runtime,
                    &mut held,
                    variable,
                    current,
                    initial_value,
                    type_spec,
                    &mut bindings,
                    &mut body,
                    &mut type_declarations,
                )?;
                let next = if let Some(by) = by {
                    held_form(ctx, runtime, &mut held, "FUNCALL", &[by, cursor])?
                } else {
                    held_form(ctx, runtime, &mut held, "CDR", &[cursor])?
                };
                updates.extend([cursor, next]);
            }
            HeldLoopClause::Across {
                variable,
                type_spec,
                vector,
            } => {
                has_iteration_driver = true;
                if let Some(type_spec) = type_spec {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
                let index = held_fresh_symbol(ctx, runtime, &mut held)?;
                let vector_binding = held_fresh_symbol(ctx, runtime, &mut held)?;
                bindings.push(held_list(
                    ctx,
                    runtime,
                    &mut held,
                    &[vector_binding, vector],
                )?);
                let zero = held.len();
                held.push(Word::fixnum(0));
                let initial_value = if let Some(type_spec) = type_spec {
                    typed_placeholder(ctx, runtime, &mut held, type_spec)?
                } else {
                    nil
                };
                bindings.push(held_list(ctx, runtime, &mut held, &[index, zero])?);
                bindings.push(held_list(
                    ctx,
                    runtime,
                    &mut held,
                    &[variable, initial_value],
                )?);
                let length = held_form(
                    ctx,
                    runtime,
                    &mut held,
                    "ARRAY-TOTAL-SIZE",
                    &[vector_binding],
                )?;
                tests.push(held_form(ctx, runtime, &mut held, ">=", &[index, length])?);
                let element = held_form(ctx, runtime, &mut held, "AREF", &[vector_binding, index])?;
                body.push(held_form(
                    ctx,
                    runtime,
                    &mut held,
                    "SETQ",
                    &[variable, element],
                )?);
                let one = held.len();
                held.push(Word::fixnum(1));
                updates.extend([
                    index,
                    held_form(ctx, runtime, &mut held, "+", &[index, one])?,
                ]);
            }
            HeldLoopClause::Repeat(count) => {
                has_iteration_driver = true;
                let counter = held_fresh_symbol(ctx, runtime, &mut held)?;
                bindings.push(held_list(ctx, runtime, &mut held, &[counter, count])?);
                let zero = held.len();
                held.push(Word::fixnum(0));
                tests.push(held_form(ctx, runtime, &mut held, "<=", &[counter, zero])?);
                let one = held.len();
                held.push(Word::fixnum(1));
                updates.extend([
                    counter,
                    held_form(ctx, runtime, &mut held, "-", &[counter, one])?,
                ]);
            }
            HeldLoopClause::While(test) => {
                follows_test = true;
                tests.push(held_form(ctx, runtime, &mut held, "NOT", &[test])?);
            }
            HeldLoopClause::Until(test) => {
                follows_test = true;
                tests.push(test);
            }
            HeldLoopClause::Always(test) => {
                let target = name.unwrap_or(nil);
                let stop = held_form(ctx, runtime, &mut held, "RETURN-FROM", &[target, nil])?;
                body.push(held_form(ctx, runtime, &mut held, "UNLESS", &[test, stop])?);
                result = held_symbol(ctx, runtime, &mut held, "T")?;
                result_kind = None;
            }
            HeldLoopClause::Never(test) => {
                let target = name.unwrap_or(nil);
                let stop = held_form(ctx, runtime, &mut held, "RETURN-FROM", &[target, nil])?;
                body.push(held_form(ctx, runtime, &mut held, "WHEN", &[test, stop])?);
                result = held_symbol(ctx, runtime, &mut held, "T")?;
                result_kind = None;
            }
            HeldLoopClause::Initially(ref forms) => initially.extend(forms),
            HeldLoopClause::Finally(ref forms) => finally.extend(forms),
            HeldLoopClause::Do(_)
            | HeldLoopClause::Thereis(_)
            | HeldLoopClause::Return(_)
            | HeldLoopClause::Accumulate { .. }
            | HeldLoopClause::Conditional { .. } => {
                expand_selectable_clause(
                    ctx,
                    runtime,
                    &mut held,
                    clause,
                    name,
                    nil,
                    it,
                    &mut bindings,
                    &mut body,
                    &mut initialized_accumulators,
                    &mut result,
                    &mut result_kind,
                )?;
            }
        }
        if ordered_tests && !matches!(clause, HeldLoopClause::ParallelStart) {
            let prelude = super::finish::ordered_prelude(
                ctx,
                runtime,
                &mut held,
                &mut tests,
                &mut body,
                (test_start, body_start, end),
            )?;
            if parallel {
                parallel_prelude.extend(prelude);
            } else if !stepped_in_place
                && matches!(
                    clause,
                    HeldLoopClause::For { .. }
                        | HeldLoopClause::EqualsThen { .. }
                        | HeldLoopClause::In { .. }
                        | HeldLoopClause::Across { .. }
                        | HeldLoopClause::Package { .. }
                        | HeldLoopClause::Repeat(_)
                )
            {
                let first = held_fresh_symbol(ctx, runtime, &mut held)?;
                let truth = held_symbol(ctx, runtime, &mut held, "T")?;
                bindings.push(held_list(ctx, runtime, &mut held, &[first, truth])?);
                if !updates.is_empty() {
                    update_forms.push(held_form(ctx, runtime, &mut held, "SETQ", &updates)?);
                    updates.clear();
                }
                let (initial, subsequent) =
                    super::finish::parallel_prelude(ctx, runtime, &mut held, first, nil, &prelude)?;
                body.push(initial);
                update_forms.push(subsequent);
            } else {
                body.extend(prelude);
            }
        }
    }
    finish(
        ctx,
        runtime,
        held,
        Finish {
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
        },
    )
}
