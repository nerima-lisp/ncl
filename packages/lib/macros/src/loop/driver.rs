//! `FOR`/`AS` clauses, each lowered to what it does on the first iteration and
//! on every later one.

use super::clause::HeldLoopClause;
use super::destructure::Variables;
use super::held::Emit;
use super::typed::{type_declaration, typed_numeric_placeholder};
use super::{
    ArithmeticPart, HashIterationKind, LimitDirection, ObjectError, PackageIterationKind, Result,
    StepDirection, Word,
};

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
        variables.declare(emit, pattern, type_spec, None)?;
        return Ok(Phase {
            steps: vec![(pattern, source)],
            ..Phase::default()
        });
    }
    let nil = emit.nil();
    let value = temporary(emit, variables, nil)?;
    Ok(Phase {
        steps: vec![(value, source)],
        assigns: variables.destructure(emit, pattern, type_spec, value)?,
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
                variables.declare(emit, variable, spec.type_spec, Some(initial))?;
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

/// `(let ((entries nil)) (maphash <collect> table) (nreverse entries))`.
fn hash_entries(emit: &mut Emit<'_>, table: usize) -> Result<usize> {
    let entries = emit.gensym()?;
    let key = emit.gensym()?;
    let value = emit.gensym()?;
    let parameters = emit.list(&[key, value])?;
    let entry = emit.form("CONS", &[key, value])?;
    let longer = emit.form("CONS", &[entry, entries])?;
    let push = emit.assign(&[(entries, longer)])?;
    let lambda = emit.form("LAMBDA", &[parameters, push])?;
    let lambda = emit.function(lambda)?;
    let walk = emit.form("MAPHASH", &[lambda, table])?;
    let result = emit.form("NREVERSE", &[entries])?;
    let nil = emit.nil();
    let binding = emit.list(&[entries, nil])?;
    let bindings = emit.list(&[binding])?;
    emit.form("LET", &[bindings, walk, result])
}

/// `FOR IN` and `FOR ON`.
fn list_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    target: (usize, Option<usize>),
    (sequence, on, by): (usize, bool, Option<usize>),
) -> Result<Driver> {
    let (variable, type_spec) = target;
    // `ON` a simple variable steps that variable through the tails itself.
    let visible = on && is_simple(emit, variable)?;
    let cursor = if visible {
        variables.declare(emit, variable, type_spec, Some(sequence))?;
        variable
    } else {
        temporary(emit, variables, sequence)?
    };
    let next = match by {
        Some(by) => {
            let step = temporary(emit, variables, by)?;
            emit.form("FUNCALL", &[step, cursor])?
        }
        None => emit.form("CDR", &[cursor])?,
    };
    let done = emit.form(if on { "ATOM" } else { "ENDP" }, &[cursor])?;
    let exit = exit_when(emit, done, end)?;
    if visible {
        return Ok(stepping_driver(cursor, next, vec![exit]));
    }
    let current = if on {
        cursor
    } else {
        emit.form("CAR", &[cursor])?
    };
    let mut first = assignment(emit, variables, target, current)?;
    first.guards.push(exit);
    Ok(cursor_driver(first, cursor, next))
}

/// `FOR ACROSS`.
fn vector_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    target: (usize, Option<usize>),
    vector: usize,
) -> Result<Driver> {
    let vector = temporary(emit, variables, vector)?;
    // LENGTH rejects arrays that are not simple in this runtime.
    let filled = emit.form("ARRAY-HAS-FILL-POINTER-P", &[vector])?;
    let fill = emit.form("FILL-POINTER", &[vector])?;
    let size = emit.form("ARRAY-TOTAL-SIZE", &[vector])?;
    let length = emit.form("IF", &[filled, fill, size])?;
    let zero = emit.fixnum(0);
    let limit = temporary(emit, variables, zero)?;
    let measure = emit.assign(&[(limit, length)])?;
    variables.setup.push(measure);
    let index = temporary(emit, variables, zero)?;
    let element = emit.form("AREF", &[vector, index])?;
    let done = emit.form(">=", &[index, limit])?;
    let exit = exit_when(emit, done, end)?;
    let one = emit.fixnum(1);
    let next = emit.form("+", &[index, one])?;
    let mut first = assignment(emit, variables, target, element)?;
    first.guards.push(exit);
    Ok(cursor_driver(first, index, next))
}

/// A variable of a hash or package clause and the form that reads its value.
struct Reader {
    pattern: usize,
    type_spec: Option<usize>,
    source: usize,
    /// Whether the variable also takes the NIL read from the exhausted cursor.
    reads_end: bool,
}

/// A driver over a snapshot list. The clauses joined to it have computed and
/// assigned their new values when it finds the list exhausted.
fn snapshot_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    cursor: usize,
    readers: &[Reader],
) -> Result<Driver> {
    let mut first = Phase::default();
    for reader in readers {
        let assigns =
            variables.destructure(emit, reader.pattern, reader.type_spec, reader.source)?;
        if reader.reads_end {
            first.bounds.extend(assigns);
        } else {
            first.settles.extend(assigns);
        }
    }
    let done = emit.form("ENDP", &[cursor])?;
    first.bounds.push(exit_when(emit, done, end)?);
    let next = emit.form("CDR", &[cursor])?;
    Ok(cursor_driver(first, cursor, next))
}

/// Hash iteration walks a snapshot of the table as a list.
fn hash_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    (variable, type_spec): (usize, Option<usize>),
    (kind, table, using): (HashIterationKind, usize, Option<(HashIterationKind, usize)>),
) -> Result<Driver> {
    let entries = emit.through_temporary(table, hash_entries)?;
    let cursor = temporary(emit, variables, entries)?;
    let entry = emit.form("CAR", &[cursor])?;
    let key = emit.form("CAR", &[entry])?;
    let value = emit.form("CDR", &[entry])?;
    let (main, other) = match kind {
        HashIterationKind::Key => (key, value),
        HashIterationKind::Value => (value, key),
    };
    let mut readers = vec![Reader {
        pattern: variable,
        type_spec,
        source: main,
        reads_end: type_spec.is_none() && is_simple(emit, variable)?,
    }];
    if let Some((_, using)) = using {
        readers.push(Reader {
            pattern: using,
            type_spec: None,
            source: other,
            reads_end: type_spec.is_none() && is_simple(emit, using)?,
        });
    }
    snapshot_driver(emit, variables, end, cursor, &readers)
}

/// Package iteration walks the list of its symbols.
fn package_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    end: usize,
    (variable, type_spec): (usize, Option<usize>),
    (kind, package): (PackageIterationKind, Option<usize>),
) -> Result<Driver> {
    let package = match package {
        Some(package) => package,
        None => emit.sym("COMMON-LISP::*PACKAGE*")?,
    };
    let mode = emit.sym(match kind {
        PackageIterationKind::Symbols => "KEYWORD::SYMBOLS",
        PackageIterationKind::PresentSymbols => "KEYWORD::PRESENT",
        PackageIterationKind::ExternalSymbols => "KEYWORD::EXTERNAL",
    })?;
    let symbols = emit.through_temporary(package, |emit, package| {
        emit.form("NCL-EXT::%PACKAGE-ITERATION-SYMBOLS", &[mode, package])
    })?;
    let cursor = temporary(emit, variables, symbols)?;
    let reader = Reader {
        pattern: variable,
        type_spec,
        source: emit.form("CAR", &[cursor])?,
        reads_end: is_simple(emit, variable)?,
    };
    snapshot_driver(emit, variables, end, cursor, &[reader])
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
