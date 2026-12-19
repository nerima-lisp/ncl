//! Convert a parsed [`LoopClause`] AST into [`HeldLoopClause`]s, pushing every
//! `Word` payload onto a `held` vector so the rest of expansion only deals in
//! GC-safe indices.

use super::clause::{HeldLoopClause, WithVariable};
use super::{LoopClause, Result, ThreadContext, Word, symbol_name};

fn hold_type_spec(held: &mut Vec<Word>, type_spec: Word) -> usize {
    let index = held.len();
    held.push(type_spec);
    index
}

/// Convert one parsed [`LoopClause`] into a [`HeldLoopClause`]. Recurses for
/// the selectable clauses nested inside a `when`/`unless`/`if` conditional
/// clause.
#[expect(
    clippy::too_many_lines,
    reason = "the helper roots each LOOP clause field while mapping all clause variants"
)]
fn hold_clause(
    ctx: &mut ThreadContext,
    held: &mut Vec<Word>,
    clause: &LoopClause,
) -> Result<HeldLoopClause> {
    Ok(match *clause {
        LoopClause::ParallelStart => HeldLoopClause::ParallelStart,
        LoopClause::ParallelEnd => HeldLoopClause::ParallelEnd,
        LoopClause::WithEnd => HeldLoopClause::WithEnd,
        LoopClause::With {
            variable,
            type_spec,
            has_init,
            init,
        } => {
            let variable_index = held.len();
            held.push(variable);
            let variable = if variable.is_cons() || variable == Word::NIL {
                WithVariable::Pattern(variable_index)
            } else {
                WithVariable::Simple(variable_index)
            };
            let type_spec = type_spec.map(|type_spec| hold_type_spec(held, type_spec));
            let init_index = held.len();
            held.push(init);
            HeldLoopClause::With {
                variable,
                type_spec,
                has_init,
                init: init_index,
            }
        }
        LoopClause::For(spec) => {
            let variable = held.len();
            held.push(spec.variable);
            let type_spec = spec
                .type_spec
                .map(|type_spec| hold_type_spec(held, type_spec));
            let init = held.len();
            held.push(spec.init);
            let step = spec.step.map(|step| {
                let index = held.len();
                held.push(step);
                index
            });
            let limit = spec.limit.map(|(direction, limit)| {
                let index = held.len();
                held.push(limit);
                (direction, index)
            });
            HeldLoopClause::For {
                variable,
                type_spec,
                has_init: spec.has_init,
                init,
                step,
                direction: spec.direction,
                limit,
            }
        }
        LoopClause::Hash(spec) => {
            symbol_name(ctx, spec.variable)?;
            let variable = held.len();
            held.push(spec.variable);
            let type_spec = spec
                .type_spec
                .map(|type_spec| hold_type_spec(held, type_spec));
            let table = held.len();
            held.push(spec.table);
            let using = spec.using.map(|(kind, variable)| {
                let index = held.len();
                held.push(variable);
                (kind, index)
            });
            HeldLoopClause::Hash {
                variable,
                type_spec,
                kind: spec.kind,
                table,
                using,
            }
        }
        LoopClause::Package(spec) => {
            symbol_name(ctx, spec.variable)?;
            let variable = held.len();
            held.push(spec.variable);
            let type_spec = spec
                .type_spec
                .map(|type_spec| hold_type_spec(held, type_spec));
            let package = spec.package.map(|package| {
                let index = held.len();
                held.push(package);
                index
            });
            HeldLoopClause::Package {
                variable,
                type_spec,
                kind: spec.kind,
                package,
            }
        }
        LoopClause::EqualsThen {
            variable,
            type_spec,
            init,
            then,
        } => {
            let variable_index = held.len();
            held.push(variable);
            let type_spec = type_spec.map(|type_spec| hold_type_spec(held, type_spec));
            let init_index = held.len();
            held.push(init);
            let then_index = then.map(|then| {
                let index = held.len();
                held.push(then);
                index
            });
            HeldLoopClause::EqualsThen {
                variable: variable_index,
                type_spec,
                init: init_index,
                then: then_index,
            }
        }
        LoopClause::In {
            variable,
            type_spec,
            sequence,
            on,
            by,
        } => {
            // `variable` may be a destructuring pattern rather than a plain
            // symbol; leaf symbols are validated once the pattern is walked
            // during body expansion.
            let variable_index = held.len();
            held.push(variable);
            let type_spec = type_spec.map(|type_spec| hold_type_spec(held, type_spec));
            let sequence_index = held.len();
            held.push(sequence);
            let by = by.map(|by| {
                let index = held.len();
                held.push(by);
                index
            });
            HeldLoopClause::In {
                variable: variable_index,
                type_spec,
                sequence: sequence_index,
                on,
                by,
            }
        }
        LoopClause::Across {
            variable,
            type_spec,
            vector,
        } => {
            symbol_name(ctx, variable)?;
            let variable_index = held.len();
            held.push(variable);
            let type_spec = type_spec.map(|type_spec| hold_type_spec(held, type_spec));
            let vector_index = held.len();
            held.push(vector);
            HeldLoopClause::Across {
                variable: variable_index,
                type_spec,
                vector: vector_index,
            }
        }
        LoopClause::Repeat(count) => {
            let index = held.len();
            held.push(count);
            HeldLoopClause::Repeat(index)
        }
        LoopClause::While(test) => {
            let index = held.len();
            held.push(test);
            HeldLoopClause::While(index)
        }
        LoopClause::Until(test) => {
            let index = held.len();
            held.push(test);
            HeldLoopClause::Until(index)
        }
        LoopClause::Initially(ref forms) => HeldLoopClause::Initially(
            forms
                .iter()
                .map(|word| {
                    let index = held.len();
                    held.push(*word);
                    index
                })
                .collect(),
        ),
        LoopClause::Finally(ref forms) => HeldLoopClause::Finally(
            forms
                .iter()
                .map(|word| {
                    let index = held.len();
                    held.push(*word);
                    index
                })
                .collect(),
        ),
        LoopClause::Do(ref forms) => HeldLoopClause::Do(
            forms
                .iter()
                .map(|word| {
                    let index = held.len();
                    held.push(*word);
                    index
                })
                .collect(),
        ),
        LoopClause::Accumulate {
            kind,
            form,
            variable,
        } => {
            let form_index = held.len();
            held.push(form);
            let variable = variable.map(|variable| {
                let index = held.len();
                held.push(variable);
                index
            });
            HeldLoopClause::Accumulate {
                kind,
                form: form_index,
                variable,
            }
        }
        LoopClause::Return(value) => {
            let index = held.len();
            held.push(value);
            HeldLoopClause::Return(index)
        }
        LoopClause::Thereis(value) => {
            let index = held.len();
            held.push(value);
            HeldLoopClause::Thereis(index)
        }
        LoopClause::Always(value) => {
            let index = held.len();
            held.push(value);
            HeldLoopClause::Always(index)
        }
        LoopClause::Never(value) => {
            let index = held.len();
            held.push(value);
            HeldLoopClause::Never(index)
        }
        LoopClause::Conditional {
            kind,
            test,
            ref then,
            ref otherwise,
        } => {
            let test_index = held.len();
            held.push(test);
            let then = hold_clauses(ctx, held, then)?;
            let otherwise = hold_clauses(ctx, held, otherwise)?;
            HeldLoopClause::Conditional {
                kind,
                test: test_index,
                then,
                otherwise,
            }
        }
    })
}

/// Convert every top-level or nested-conditional clause in `clauses`.
pub(super) fn hold_clauses(
    ctx: &mut ThreadContext,
    held: &mut Vec<Word>,
    clauses: &[LoopClause],
) -> Result<Vec<HeldLoopClause>> {
    let mut result = Vec::with_capacity(clauses.len());
    for clause in clauses {
        result.push(hold_clause(ctx, held, clause)?);
    }
    Ok(result)
}
