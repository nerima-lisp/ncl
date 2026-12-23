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

/// New values computed together, then the tests that guard the assignments,
/// then those assignments, then the arithmetic bounds.
#[derive(Clone, Default)]
struct Phase {
    advance: Vec<(usize, usize)>,
    tests: Vec<usize>,
    assigns: Vec<usize>,
    bounds: Vec<usize>,
}

pub(super) struct Driver {
    first: Phase,
    /// `None` when later iterations do what the first one does.
    later: Option<Phase>,
}

impl Driver {
    /// Remove the first step, which the caller runs itself, and return its
    /// forms. Only for drivers without termination tests.
    pub fn take_first(&mut self, emit: &mut Emit<'_>) -> Result<Vec<usize>> {
        let first = std::mem::take(&mut self.first);
        let mut forms = Vec::new();
        if !first.advance.is_empty() {
            forms.push(emit.assign(&first.advance)?);
        }
        forms.extend_from_slice(&first.assigns);
        self.later.get_or_insert(first);
        Ok(forms)
    }
}

pub(super) struct Loop {
    /// The tag that starts the epilogue.
    pub end: usize,
    /// Set until the first pass through the body completes.
    pub first: Option<usize>,
}

fn emit_phase(emit: &mut Emit<'_>, phases: &[&Phase], end: usize) -> Result<Vec<usize>> {
    let mut forms = Vec::new();
    let advance = phases
        .iter()
        .flat_map(|phase| phase.advance.iter().copied())
        .collect::<Vec<_>>();
    if !advance.is_empty() {
        forms.push(emit.assign(&advance)?);
    }
    for &test in phases.iter().flat_map(|phase| &phase.tests) {
        forms.push(exit_when(emit, test, end)?);
    }
    forms.extend(
        phases
            .iter()
            .flat_map(|phase| phase.assigns.iter().copied()),
    );
    // A finished arithmetic clause still lets the rest of its group step.
    for &bound in phases.iter().flat_map(|phase| &phase.bounds) {
        forms.push(exit_when(emit, bound, end)?);
    }
    Ok(forms)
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
    let first_forms = emit_phase(emit, &first, state.end)?;
    if drivers.iter().all(|driver| driver.later.is_none()) {
        return Ok(first_forms);
    }
    let later = drivers
        .iter()
        .map(|driver| driver.later.as_ref().unwrap_or(&driver.first))
        .collect::<Vec<_>>();
    let later_forms = emit_phase(emit, &later, state.end)?;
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

/// A `FOR` over a list held in a cursor that advances by `next`.
fn cursor_driver(
    emit: &mut Emit<'_>,
    cursor: usize,
    next: usize,
    test: &str,
    assigns: Vec<usize>,
) -> Result<Driver> {
    let test = emit.form(test, &[cursor])?;
    let first = Phase {
        advance: Vec::new(),
        tests: vec![test],
        assigns,
        bounds: Vec::new(),
    };
    let later = Phase {
        advance: vec![(cursor, next)],
        ..first.clone()
    };
    Ok(Driver {
        first,
        later: Some(later),
    })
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

fn arithmetic(emit: &mut Emit<'_>, variables: &mut Variables, spec: &Arithmetic) -> Result<Driver> {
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
        bounds.push(emit.form(operator, &[variable, value])?);
    }
    let first = Phase {
        bounds,
        ..Phase::default()
    };
    let later = Phase {
        advance: vec![(variable, next)],
        ..first.clone()
    };
    Ok(Driver {
        first,
        later: Some(later),
    })
}

fn equals(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    (variable, type_spec, init, then): (usize, Option<usize>, usize, Option<usize>),
    parallel: bool,
) -> Result<Driver> {
    let word = emit.get(variable)?;
    if !parallel && !word.is_cons() && word != Word::NIL {
        let first = Phase {
            assigns: variables.destructure(emit, variable, type_spec, init)?,
            ..Phase::default()
        };
        let later = then
            .map(|then| {
                Ok::<_, ObjectError>(Phase {
                    assigns: vec![emit.assign(&[(variable, then)])?],
                    ..Phase::default()
                })
            })
            .transpose()?;
        return Ok(Driver { first, later });
    }
    // The value is computed with every other new value of this step, before
    // any variable of the group changes.
    let nil = emit.nil();
    let value = temporary(emit, variables, nil)?;
    let first = Phase {
        advance: vec![(value, init)],
        assigns: variables.destructure(emit, variable, type_spec, value)?,
        ..Phase::default()
    };
    let later = then.map(|then| Phase {
        advance: vec![(value, then)],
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
    (variable, type_spec): (usize, Option<usize>),
    (sequence, on, by): (usize, bool, Option<usize>),
) -> Result<Driver> {
    let cursor = temporary(emit, variables, sequence)?;
    let step = by.map(|by| temporary(emit, variables, by)).transpose()?;
    let current = if on {
        cursor
    } else {
        emit.form("CAR", &[cursor])?
    };
    let assigns = variables.destructure(emit, variable, type_spec, current)?;
    let next = match step {
        Some(step) => emit.form("FUNCALL", &[step, cursor])?,
        None => emit.form("CDR", &[cursor])?,
    };
    cursor_driver(
        emit,
        cursor,
        next,
        if on { "ATOM" } else { "ENDP" },
        assigns,
    )
}

/// `FOR ACROSS`.
fn vector_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    (variable, type_spec): (usize, Option<usize>),
    vector: usize,
) -> Result<Driver> {
    let vector = temporary(emit, variables, vector)?;
    // LENGTH rejects arrays that are not simple in this runtime.
    let filled = emit.form("ARRAY-HAS-FILL-POINTER-P", &[vector])?;
    let fill = emit.form("FILL-POINTER", &[vector])?;
    let size = emit.form("ARRAY-TOTAL-SIZE", &[vector])?;
    let length = emit.form("IF", &[filled, fill, size])?;
    let zero = emit.fixnum(0);
    let index = temporary(emit, variables, zero)?;
    let element = emit.form("AREF", &[vector, index])?;
    let assigns = variables.destructure(emit, variable, type_spec, element)?;
    let test = emit.form(">=", &[index, length])?;
    let one = emit.fixnum(1);
    let next = emit.form("+", &[index, one])?;
    let first = Phase {
        advance: Vec::new(),
        tests: vec![test],
        assigns,
        bounds: Vec::new(),
    };
    let later = Phase {
        advance: vec![(index, next)],
        ..first.clone()
    };
    Ok(Driver {
        first,
        later: Some(later),
    })
}

/// Hash iteration walks a snapshot of the table as a list.
fn hash_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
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
    let mut assigns = variables.destructure(emit, variable, type_spec, main)?;
    if let Some((_, using)) = using {
        assigns.extend(variables.destructure(emit, using, None, other)?);
    }
    let next = emit.form("CDR", &[cursor])?;
    cursor_driver(emit, cursor, next, "ENDP", assigns)
}

/// Package iteration walks the list of its symbols.
fn package_driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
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
    let current = emit.form("CAR", &[cursor])?;
    let assigns = variables.destructure(emit, variable, type_spec, current)?;
    let next = emit.form("CDR", &[cursor])?;
    cursor_driver(emit, cursor, next, "ENDP", assigns)
}

/// Lower one `FOR` clause, adding its variables to the current scope.
pub(super) fn driver(
    emit: &mut Emit<'_>,
    variables: &mut Variables,
    clause: &HeldLoopClause,
    parallel: bool,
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
        } => equals(emit, variables, (variable, type_spec, init, then), parallel),
        HeldLoopClause::In {
            variable,
            type_spec,
            sequence,
            on,
            by,
        } => list_driver(emit, variables, (variable, type_spec), (sequence, on, by)),
        HeldLoopClause::Across {
            variable,
            type_spec,
            vector,
        } => vector_driver(emit, variables, (variable, type_spec), vector),
        HeldLoopClause::Hash {
            variable,
            type_spec,
            kind,
            table,
            using,
        } => hash_driver(emit, variables, (variable, type_spec), (kind, table, using)),
        HeldLoopClause::Package {
            variable,
            type_spec,
            kind,
            package,
        } => package_driver(emit, variables, (variable, type_spec), (kind, package)),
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
