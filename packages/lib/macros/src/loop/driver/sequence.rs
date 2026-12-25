//! The `FOR`/`AS` clauses that walk a cursor over a list, vector, hash table or
//! package.

use super::{
    Driver, Phase, assignment, cursor_driver, exit_when, is_simple, stepping_driver, temporary,
};
use crate::r#loop::destructure::{Initial, Variables};
use crate::r#loop::held::Emit;
use crate::r#loop::typed::Unset;
use crate::r#loop::{HashIterationKind, PackageIterationKind, Result};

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
pub(super) fn list_driver(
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
        variables.declare(emit, variable, type_spec, Initial::Form(sequence))?;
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
    let stop = exit_when(emit, done, end)?;
    if visible {
        return Ok(stepping_driver(cursor, next, vec![stop]));
    }
    let current = if on {
        cursor
    } else {
        emit.form("CAR", &[cursor])?
    };
    let mut first = assignment(emit, variables, target, current)?;
    first.guards.push(stop);
    Ok(cursor_driver(first, cursor, next))
}

/// `FOR ACROSS`.
pub(super) fn vector_driver(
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
    let stop = exit_when(emit, done, end)?;
    let one = emit.fixnum(1);
    let next = emit.form("+", &[index, one])?;
    let mut first = assignment(emit, variables, target, element)?;
    first.guards.push(stop);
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
        let assigns = variables.destructure(
            emit,
            reader.pattern,
            reader.type_spec,
            reader.source,
            Unset::Assigned,
        )?;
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
pub(super) fn hash_driver(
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
pub(super) fn package_driver(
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
