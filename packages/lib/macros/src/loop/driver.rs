//! `FOR`/`AS` clauses, each lowered to what it does on the first iteration and
//! on every later one.

use super::clause::HeldLoopClause;
use super::destructure::{Initial, Variables};
use super::held::Emit;
use super::typed::{Unset, type_declaration, typed_numeric_placeholder};
use super::{ArithmeticPart, LimitDirection, ObjectError, Result, StepDirection, Word};
use sequence::{hash_driver, list_driver, package_driver, vector_driver};

mod sequence;

/// One pass over a clause, in evaluation order. Clauses joined by `AND` finish
/// each stage together before the next one starts.
#[derive(Clone, Default)]
struct Phase {
    /// Hidden cursors and their next values.
    advance: Vec<(usize, usize)>,
    /// Exits taken before any new value is computed.
    guards: Vec<usize>,
    /// Variables and their new values, all computed before any is assigned.
    steps: Vec<(usize, usize)>,
    /// Assignments that destructure the new values.
    assigns: Vec<usize>,
    /// Exits that test the new values.
    bounds: Vec<usize>,
    /// Assignments made only when no exit was taken.
    settles: Vec<usize>,
}

pub(super) struct Driver {
    first: Phase,
    /// `None` when later iterations do what the first one does.
    later: Option<Phase>,
}

pub(super) struct Loop {
    /// The tag that starts the epilogue.
    pub end: usize,
    /// Set until the first pass through the body completes.
    pub first: Option<usize>,
}

/// What `pick` selects from every phase, in clause order.
fn stage<T: Copy>(phases: &[&Phase], pick: fn(&Phase) -> &Vec<T>) -> Vec<T> {
    phases
        .iter()
        .flat_map(|phase| pick(phase).iter().copied())
        .collect()
}

fn emit_phase(emit: &mut Emit<'_>, phases: &[&Phase]) -> Result<Vec<usize>> {
    let advance = stage(phases, |phase| &phase.advance);
    let steps = stage(phases, |phase| &phase.steps);
    let mut body = Vec::new();
    if !advance.is_empty() {
        body.push(emit.assign(&advance)?);
    }
    body.extend(stage(phases, |phase| &phase.guards));
    if !steps.is_empty() {
        body.push(emit.assign(&steps)?);
    }
    body.extend(stage(phases, |phase| &phase.assigns));
    body.extend(stage(phases, |phase| &phase.bounds));
    body.extend(stage(phases, |phase| &phase.settles));
    Ok(body)
}

/// `(when test (go end))`.
fn exit_when(emit: &mut Emit<'_>, test: usize, end: usize) -> Result<usize> {
    let go = emit.form("GO", &[end])?;
    emit.form("WHEN", &[test, go])
}

/// The body forms for one clause, or for clauses joined by `AND`.
pub(super) fn emit_group(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    state: &mut Loop,
    drivers: &[Driver],
) -> Result<Vec<usize>> {
    let first = drivers
        .iter()
        .map(|driver| &driver.first)
        .collect::<Vec<_>>();
    let first_forms = emit_phase(emit, &first)?;
    if drivers.iter().all(|driver| driver.later.is_none()) {
        return Ok(first_forms);
    }
    let later = drivers
        .iter()
        .map(|driver| driver.later.as_ref().unwrap_or(&driver.first))
        .collect::<Vec<_>>();
    let later_forms = emit_phase(emit, &later)?;
    let flag = if let Some(flag) = state.first {
        flag
    } else {
        let flag = emit.gensym()?;
        let truth = emit.sym("T")?;
        variables.bind(emit, flag, truth)?;
        state.first = Some(flag);
        flag
    };
    let first_form = emit.progn(&first_forms)?;
    let later_form = emit.progn(&later_forms)?;
    Ok(vec![emit.form("IF", &[flag, first_form, later_form])?])
}

/// Bind a fresh variable to the value of `value`.
fn temporary(emit: &mut Emit<'_>, variables: &mut Variables, value: usize) -> Result<usize> {
    let temporary = emit.gensym()?;
    variables.bind(emit, temporary, value)?;
    Ok(temporary)
}

fn is_simple(emit: &Emit<'_>, variable: usize) -> Result<bool> {
    let word = emit.get(variable)?;
    Ok(!word.is_cons() && word != Word::NIL)
}

/// A pass that gives `pattern` the value of the form `source`.
fn assignment(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    (pattern, type_spec): (usize, Option<usize>),
    source: usize,
) -> Result<Phase> {
    if is_simple(emit, pattern)? {
        variables.declare(emit, pattern, type_spec, Initial::Unset(Unset::Assigned))?;
        return Ok(Phase {
            steps: vec![(pattern, source)],
            ..Phase::default()
        });
    }
    let nil = emit.nil();
    let value = temporary(emit, variables, nil)?;
    Ok(Phase {
        steps: vec![(value, source)],
        assigns: variables.destructure(emit, pattern, type_spec, value, Unset::Assigned)?,
        ..Phase::default()
    })
}

/// A driver whose hidden `cursor` moves to `next` before every later pass.
fn cursor_driver(first: Phase, cursor: usize, next: usize) -> Driver {
    let later = Phase {
        advance: vec![(cursor, next)],
        ..first.clone()
    };
    Driver {
        first,
        later: Some(later),
    }
}

/// A driver whose `variable` is bound to its first value and then steps to
/// `next`, leaving the loop when a bound rejects the value.
fn stepping_driver(variable: usize, next: usize, bounds: Vec<usize>) -> Driver {
    let first = Phase {
        bounds,
        ..Phase::default()
    };
    let later = Phase {
        steps: vec![(variable, next)],
        ..first.clone()
    };
    Driver {
        first,
        later: Some(later),
    }
}

struct Arithmetic {
    variable: usize,
    type_spec: Option<usize>,
    init: Option<usize>,
    step: Option<usize>,
    direction: Option<StepDirection>,
    limit: Option<(LimitDirection, usize)>,
    order: [ArithmeticPart; 3],
}

fn arithmetic(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    spec: &Arithmetic,
) -> Result<Driver> {
    let variable = if emit.get(spec.variable)? == Word::NIL {
        emit.gensym()?
    } else {
        spec.variable
    };
    let mut limit = None;
    let mut step = None;
    for part in spec.order {
        match part {
            ArithmeticPart::Start => {
                let initial = match (spec.init, spec.type_spec) {
                    (Some(initial), _) => initial,
                    (None, Some(type_spec)) => typed_numeric_placeholder(emit, type_spec)?,
                    (None, None) => emit.fixnum(0),
                };
                variables.declare(emit, variable, spec.type_spec, Initial::Form(initial))?;
            }
            ArithmeticPart::Limit => {
                if let Some((kind, value)) = spec.limit {
                    limit = Some((kind, temporary(emit, variables, value)?));
                }
            }
            ArithmeticPart::By => {
                if let Some(value) = spec.step {
                    step = Some(temporary(emit, variables, value)?);
                }
            }
        }
    }
    let one = emit.fixnum(1);
    let step = step.unwrap_or(one);
    let down = matches!(spec.direction, Some(StepDirection::DownFrom))
        || matches!(
            spec.limit,
            Some((LimitDirection::DownTo | LimitDirection::Above, _))
        );
    let next = emit.form(if down { "-" } else { "+" }, &[variable, step])?;
    let mut bounds = Vec::new();
    if let Some((kind, value)) = limit {
        let operator = match (down, kind) {
            (false, LimitDirection::Below) => ">=",
            (false, _) => ">",
            (true, LimitDirection::Above) => "<=",
            (true, _) => "<",
        };
        let done = emit.form(operator, &[variable, value])?;
        bounds.push(exit_when(emit, done, end)?);
    }
    Ok(stepping_driver(variable, next, bounds))
}

fn equals(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    target: (usize, Option<usize>),
    (init, then): (usize, Option<usize>),
) -> Result<Driver> {
    let first = assignment(emit, variables, target, init)?;
    let later = then.map(|then| Phase {
        steps: first
            .steps
            .iter()
            .map(|&(variable, _)| (variable, then))
            .collect(),
        ..first.clone()
    });
    Ok(Driver { first, later })
}

/// Lower one `FOR` clause, adding its variables to the current scope.
pub(super) fn driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    clause: &HeldLoopClause,
) -> Result<Driver> {
    match *clause {
        HeldLoopClause::For {
            variable,
            type_spec,
            has_init,
            init,
            step,
            direction,
            limit,
            order,
        } => arithmetic(
            emit,
            variables,
            end,
            &Arithmetic {
                variable,
                type_spec,
                init: has_init.then_some(init),
                step,
                direction,
                limit,
                order,
            },
        ),
        HeldLoopClause::EqualsThen {
            variable,
            type_spec,
            init,
            then,
        } => equals(emit, variables, (variable, type_spec), (init, then)),
        HeldLoopClause::In {
            variable,
            type_spec,
            sequence,
            on,
            by,
        } => list_driver(
            emit,
            variables,
            end,
            (variable, type_spec),
            (sequence, on, by),
        ),
        HeldLoopClause::Across {
            variable,
            type_spec,
            vector,
        } => vector_driver(emit, variables, end, (variable, type_spec), vector),
        HeldLoopClause::Hash {
            variable,
            type_spec,
            kind,
            table,
            using,
        } => hash_driver(
            emit,
            variables,
            end,
            (variable, type_spec),
            (kind, table, using),
        ),
        HeldLoopClause::Package {
            variable,
            type_spec,
            kind,
            package,
        } => package_driver(emit, variables, end, (variable, type_spec), (kind, package)),
        // check-added-lines: allow(wildcard) only FOR clauses reach here.
        _ => Err(ObjectError::TypeError),
    }
}

/// `repeat` counts down at its own position in the body.
pub(super) fn repeat(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    state: &Loop,
    count: usize,
) -> Result<usize> {
    let counter = temporary(emit, variables, count)?;
    let zero = emit.fixnum(0);
    let done = emit.form("<=", &[counter, zero])?;
    let go = emit.form("GO", &[state.end])?;
    let one = emit.fixnum(1);
    let next = emit.form("-", &[counter, one])?;
    let decrement = emit.assign(&[(counter, next)])?;
    emit.form("IF", &[done, go, decrement])
}

/// A declaration for a variable bound outside [`Variables::declare`].
pub(super) fn declare_type(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    type_spec: usize,
    variable: usize,
) -> Result<()> {
    let declaration = type_declaration(emit, type_spec, variable)?;
    variables.declarations.push(declaration);
    Ok(())
}
