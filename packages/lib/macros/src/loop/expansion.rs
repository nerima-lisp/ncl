use super::clause::HeldLoopClause;
use super::conditional::{bind_for_variable, expand_selectable_clause, find_it_word};
use super::hash::wrap_hash_iteration;
use super::held::{
    expand_body, form, held_form, held_fresh_symbol, held_get, held_list, held_symbol,
};
use super::holding::hold_clauses;
use super::typed::{type_declaration, typed_numeric_placeholder, typed_placeholder};
use super::{
    AccumulatorKind, LimitDirection, LoopAst, ObjectError, Result, Runtime, StepDirection,
    ThreadContext, Word,
};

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
    let mut initial_settings = Vec::new();
    let mut tests = Vec::new();
    let mut body = Vec::new();
    let mut type_declarations = Vec::new();
    let mut initially: Vec<usize> = Vec::new();
    let mut finally: Vec<usize> = Vec::new();
    let nil = held.len();
    held.push(Word::NIL);
    let mut result = nil;
    let mut result_kind = None;
    let mut initialized_accumulators = Vec::new();
    let mut hash_iteration = None;
    let mut has_iteration_driver = false;

    for clause in &clauses {
        match *clause {
            HeldLoopClause::With {
                variable,
                type_spec,
                has_init,
                init,
            } => {
                let init = if has_init {
                    init
                } else if let Some(type_spec) = type_spec {
                    typed_placeholder(ctx, runtime, &mut held, type_spec)?
                } else {
                    init
                };
                bindings.push(held_list(ctx, runtime, &mut held, &[variable, init])?);
                if let Some(type_spec) = type_spec {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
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
                let step = if spec_step.is_some() {
                    spec_step.ok_or(ObjectError::TypeError)?
                } else {
                    let step = held.len();
                    held.push(Word::fixnum(
                        if matches!(direction, Some(StepDirection::DownFrom)) {
                            -1
                        } else {
                            1
                        },
                    ));
                    step
                };
                let down = matches!(direction, Some(StepDirection::DownFrom))
                    || matches!(
                        limit.map(|(kind, _)| kind),
                        Some(LimitDirection::DownTo | LimitDirection::Above)
                    );
                let operator = if down { "-" } else { "+" };
                let update = held_form(ctx, runtime, &mut held, operator, &[variable, step])?;
                updates.extend([variable, update]);
                if let Some((limit_direction, limit)) = limit {
                    let operator = if down {
                        if matches!(limit_direction, LimitDirection::Above) {
                            "<="
                        } else {
                            "<"
                        }
                    } else if matches!(limit_direction, LimitDirection::Below) {
                        ">="
                    } else {
                        ">"
                    };
                    tests.push(held_form(
                        ctx,
                        runtime,
                        &mut held,
                        operator,
                        &[variable, limit],
                    )?);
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
                let package = if let Some(package) = package {
                    package
                } else {
                    held_symbol(ctx, runtime, &mut held, "COMMON-LISP::*PACKAGE*")?
                };
                let mode = held_symbol(
                    ctx,
                    runtime,
                    &mut held,
                    match kind {
                        super::PackageIterationKind::Symbols => "KEYWORD::SYMBOLS",
                        super::PackageIterationKind::PresentSymbols => "KEYWORD::PRESENT",
                        super::PackageIterationKind::ExternalSymbols => "KEYWORD::EXTERNAL",
                    },
                )?;
                let sequence = held_form(
                    ctx,
                    runtime,
                    &mut held,
                    "NCL-EXT::%PACKAGE-ITERATION-SYMBOLS",
                    &[mode, package],
                )?;
                let cursor = held_fresh_symbol(ctx, runtime, &mut held)?;
                let initial_value = if let Some(type_spec) = type_spec {
                    typed_placeholder(ctx, runtime, &mut held, type_spec)?
                } else {
                    nil
                };
                bindings.push(held_list(ctx, runtime, &mut held, &[cursor, sequence])?);
                tests.push(held_form(ctx, runtime, &mut held, "ENDP", &[cursor])?);
                let current = held_form(ctx, runtime, &mut held, "CAR", &[cursor])?;
                bindings.push(held_list(
                    ctx,
                    runtime,
                    &mut held,
                    &[variable, initial_value],
                )?);
                initial_settings.push(held_form(
                    ctx,
                    runtime,
                    &mut held,
                    "SETQ",
                    &[variable, current],
                )?);
                let next = held_form(ctx, runtime, &mut held, "CDR", &[cursor])?;
                updates.extend([cursor, next, variable, current]);
                if let Some(type_spec) = type_spec {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
            }
            HeldLoopClause::EqualsThen {
                variable,
                type_spec,
                init,
                then,
            } => {
                has_iteration_driver = true;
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
                initial_settings.push(held_form(
                    ctx,
                    runtime,
                    &mut held,
                    "SETQ",
                    &[variable, init],
                )?);
                updates.extend([variable, then.unwrap_or(init)]);
            }
            HeldLoopClause::In {
                variable,
                type_spec,
                sequence,
                on,
                by,
            } => {
                has_iteration_driver = true;
                if let Some(type_spec) = type_spec {
                    type_declarations.push(type_declaration(
                        ctx, runtime, &mut held, type_spec, variable,
                    )?);
                }
                let cursor = held_fresh_symbol(ctx, runtime, &mut held)?;
                let initial_value = if let Some(type_spec) = type_spec {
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
                    &mut bindings,
                    &mut body,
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
                tests.push(held_form(ctx, runtime, &mut held, "NOT", &[test])?);
            }
            HeldLoopClause::Until(test) => tests.push(test),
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
    }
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
    let mut block_body = initial_settings;
    block_body.extend(initially);
    block_body.push(loop_body);
    block_body.extend(finally);
    block_body.push(value);
    let block_progn = held_form(ctx, runtime, &mut held, "PROGN", &block_body)?;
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

fn expand_simple_loop(ctx: &mut ThreadContext, runtime: &Runtime, body: &[Word]) -> Result {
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
