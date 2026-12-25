//! Expanders for `DEFPACKAGE` and `IN-PACKAGE`.
//!
//! Both macros rewrite their form into ordinary calls on the package
//! builtins registered by `ncl-lib-packages` (`MAKE-PACKAGE`,
//! `FIND-PACKAGE`, `USE-PACKAGE`, `SHADOW`, `EXPORT`, `IMPORT`,
//! `SHADOWING-IMPORT`, `INTERN`, and `FIND-SYMBOL`). Neither
//! macro performs a heap mutation itself; like the other expanders in this
//! crate, they only build a new form for the evaluator to run.
//!
//! Every intermediate value that survives an allocation (building one
//! sub-form can allocate cons cells, a symbol, or a string while an earlier
//! sub-form's `Word` is still needed) is kept inside a single `held: Vec<Word>`
//! accumulator that is re-rooted through [`ncl_object::with_roots`] on every
//! allocating step, mirroring `iteration.rs`'s `held_form` idiom.

#![expect(
    clippy::redundant_pub_crate,
    reason = "items stay crate-visible; workspace will enable unreachable_pub, which conflicts with this nursery lint"
)]

use ncl_object::{MultipleValues, ObjectError, Runtime, ThreadContext, Word};

use crate::defining::{form_elements, required};
use crate::form::{fresh_symbol, list, symbol};

mod options;
use options::{designator_text, ensure_disjoint_names, single_option};

type Result<T = Word> = std::result::Result<T, ObjectError>;

fn held_value(held: &[Word], index: usize) -> Result<Word> {
    held.get(index).copied().ok_or(ObjectError::TypeError)
}

/// Verify that `held[0]` is the symbol `name`, re-rooting `held` across the
/// (possibly allocating, first-use) lookup of that symbol.
///
/// `defining::ensure_form_operator` cannot be reused here: it interns its
/// own comparison symbol without taking `held`'s current backing storage as
/// a root, so under `gc_stress` an allocation inside it can leave every
/// value already copied into `held` pointing at stale, pre-collection
/// addresses.
fn held_ensure_operator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
) -> Result<()> {
    held_symbol(ctx, runtime, held, name)?;
    let operator = held.pop().ok_or(ObjectError::TypeError)?;
    if held.first() == Some(&operator) {
        Ok(())
    } else {
        Err(ObjectError::TypeError)
    }
}

/// Append the word that `allocate` creates, refreshing `held` across it.
fn held_allocation(
    ctx: &mut ThreadContext,
    held: &mut Vec<Word>,
    allocate: impl FnOnce(&mut ThreadContext) -> Result<Word>,
) -> Result<usize> {
    let (value, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let value = allocate(ctx)?;
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((value, refreshed))
    })?;
    *held = refreshed;
    held.push(value);
    Ok(held.len() - 1)
}

/// Build `(value-at-index...)` from already-held values and append it.
fn held_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
) -> Result<usize> {
    let values = indexes
        .iter()
        .map(|index| held_value(held, *index))
        .collect::<Result<Vec<_>>>()?;
    held_allocation(ctx, held, |ctx| list(ctx, runtime, &values))
}

/// Build `(operator arg-at-index...)` from already-held values and append it.
fn held_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    operator: &str,
    indexes: &[usize],
) -> Result<usize> {
    let mut form = Vec::with_capacity(indexes.len() + 1);
    form.push(held_symbol(ctx, runtime, held, operator)?);
    form.extend_from_slice(indexes);
    held_list(ctx, runtime, held, &form)
}

fn held_quote(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
) -> Result<usize> {
    held_form(ctx, runtime, held, "QUOTE", &[index])
}

/// Hold `(QUOTE (name...))` with the string of each designator at `indexes`.
///
/// The names are one constant, so the depth of the form does not grow with
/// their number.
fn held_quoted_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
) -> Result<usize> {
    let names = indexes
        .iter()
        .map(|index| held_designator_string(ctx, runtime, held, *index))
        .collect::<Result<Vec<_>>>()?;
    let names = held_list(ctx, runtime, held, &names)?;
    held_quote(ctx, runtime, held, names)
}

/// Hold `(MAPCAR (FUNCTION (LAMBDA (name) body)) (QUOTE (name...)))` for the
/// designators at `indexes`, where the body refers to the variable `name`.
fn held_map_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (name, body): (usize, usize),
    indexes: &[usize],
) -> Result<usize> {
    let parameters = held_list(ctx, runtime, held, &[name])?;
    let lambda = held_form(ctx, runtime, held, "LAMBDA", &[parameters, body])?;
    let function = held_form(ctx, runtime, held, "FUNCTION", &[lambda])?;
    let names = held_quoted_names(ctx, runtime, held, indexes)?;
    held_form(ctx, runtime, held, "MAPCAR", &[function, names])
}

/// Hold the form that interns the designators at `indexes` in `package` and
/// exports the symbols.
fn held_export(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
    package: usize,
) -> Result<usize> {
    let name = held_allocation(ctx, held, |ctx| fresh_symbol(ctx, runtime))?;
    let intern = held_form(ctx, runtime, held, "INTERN", &[name, package])?;
    let symbols = held_map_names(ctx, runtime, held, (name, intern), indexes)?;
    held_form(ctx, runtime, held, "EXPORT", &[symbols, package])
}

fn held_designator_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
) -> Result<usize> {
    let word = held_value(held, index)?;
    let text = designator_text(ctx, word)?;
    held_string(ctx, runtime, held, &text)
}

fn held_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
) -> Result<usize> {
    held_allocation(ctx, held, |ctx| symbol(ctx, runtime, name))
}

fn held_make_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: usize,
    nicknames: &[usize],
    documentation: Option<usize>,
    size: Option<usize>,
) -> Result<usize> {
    let mut indexes = vec![name];
    if !nicknames.is_empty() {
        let nickname_data = held_quoted_names(ctx, runtime, held, nicknames)?;
        let nicknames_key = held_string(ctx, runtime, held, "NICKNAMES")?;
        indexes.extend([nicknames_key, nickname_data]);
    }
    if let Some(index) = documentation {
        let key = held_string(ctx, runtime, held, "DOCUMENTATION")?;
        indexes.extend([key, index]);
    }
    if let Some(index) = size {
        let key = held_string(ctx, runtime, held, "SIZE")?;
        indexes.extend([key, index]);
    }
    held_form(ctx, runtime, held, "MAKE-PACKAGE", &indexes)
}

fn held_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    text: &str,
) -> Result<usize> {
    let chars: Vec<char> = text.chars().collect();
    held_allocation(ctx, held, |ctx| {
        ncl_object::make_string(ctx, runtime, &chars)
    })
}

/// Hold `'PACKAGE-ERROR :PACKAGE package`, the arguments that make `ERROR` or
/// `CERROR` signal a `PACKAGE-ERROR` about `package`.
fn held_package_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    package: usize,
) -> Result<[usize; 3]> {
    let condition = held_symbol(ctx, runtime, held, "PACKAGE-ERROR")?;
    let condition = held_quote(ctx, runtime, held, condition)?;
    let key = held_symbol(ctx, runtime, held, "KEYWORD::PACKAGE")?;
    Ok([condition, key, package])
}

/// Hold a form that yields the symbol `name` of `package`.
///
/// A missing symbol signals a correctable `PACKAGE-ERROR`, and continuing
/// interns the symbol (CLHS `DEFPACKAGE`, `:import-from`).
fn held_imported_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: usize,
    package: usize,
) -> Result<usize> {
    let name = held_designator_string(ctx, runtime, held, name)?;
    let found = held_allocation(ctx, held, |ctx| fresh_symbol(ctx, runtime))?;
    let status = held_allocation(ctx, held, |ctx| fresh_symbol(ctx, runtime))?;
    let variables = held_list(ctx, runtime, held, &[found, status])?;
    let find = held_form(ctx, runtime, held, "FIND-SYMBOL", &[name, package])?;
    let mut signal = vec![held_string(ctx, runtime, held, "Intern the symbol.")?];
    signal.extend(held_package_error(ctx, runtime, held, package)?);
    let signal = held_form(ctx, runtime, held, "CERROR", &signal)?;
    let intern = held_form(ctx, runtime, held, "INTERN", &[name, package])?;
    let missing = held_form(ctx, runtime, held, "PROGN", &[signal, intern])?;
    let selected = held_form(ctx, runtime, held, "IF", &[status, found, missing])?;
    held_form(
        ctx,
        runtime,
        held,
        "MULTIPLE-VALUE-BIND",
        &[variables, find, selected],
    )
}

/// Hold `(operator (LIST symbol...) target)` for one `:import-from` or
/// `:shadowing-import-from` clause.
fn held_import(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    operator: &str,
    (source_package, names): (usize, Vec<usize>),
    target: usize,
) -> Result<usize> {
    let source_package = held_quote(ctx, runtime, held, source_package)?;
    let symbols = names
        .into_iter()
        .map(|name| held_imported_symbol(ctx, runtime, held, name, source_package))
        .collect::<Result<Vec<_>>>()?;
    let symbols = held_form(ctx, runtime, held, "LIST", &symbols)?;
    held_form(ctx, runtime, held, operator, &[symbols, target])
}

/// `(DEFPACKAGE name options...)`.
///
/// Expands to a `PROGN` that creates the package (if it does not already
/// exist), applies the package options, and returns the package. Options apply
/// in the order of CLHS `DEFPACKAGE`: `:shadow` and `:shadowing-import-from`
/// first, so that `:use` finds no name conflict with them.
#[expect(
    clippy::too_many_lines,
    reason = "expands each DEFPACKAGE clause in order"
)]
pub(crate) fn defpackage(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut MultipleValues,
) -> Result<Word> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    ncl_object::with_roots(ctx, &parts, |ctx, roots| {
        let mut held = roots.iter().map(|root| **root).collect::<Vec<_>>();
        held_ensure_operator(ctx, runtime, &mut held, "DEFPACKAGE")?;
        let name_index = 1;
        held_value(&held, name_index)?;

        let mut use_indexes = Vec::new();
        let mut export_indexes = Vec::new();
        let mut shadow_indexes = Vec::new();
        let mut nickname_indexes = Vec::new();
        let mut intern_indexes = Vec::new();
        let mut import_from_clauses: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut shadowing_import_from_clauses: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut documentation_index = None;
        let mut size_index = None;
        for clause_index in 2..held.len() {
            let clause = held_value(&held, clause_index)?;
            let clause_parts = form_elements(ctx, clause)?;
            let clause_head = clause_parts
                .first()
                .copied()
                .ok_or(ObjectError::TypeError)?;
            let head_text = designator_text(ctx, clause_head)?;
            let rest = clause_parts.get(1..).unwrap_or(&[]);
            let base = held.len();
            held.extend_from_slice(rest);
            let indexes: Vec<usize> = (base..held.len()).collect();
            match head_text.as_str() {
                "USE" => use_indexes.extend(indexes),
                "EXPORT" => export_indexes.extend(indexes),
                "SHADOW" => shadow_indexes.extend(indexes),
                "NICKNAMES" => nickname_indexes.extend(indexes),
                "INTERN" => intern_indexes.extend(indexes),
                "IMPORT-FROM" => {
                    let package = indexes.first().copied().ok_or(ObjectError::TypeError)?;
                    import_from_clauses.push((package, indexes.into_iter().skip(1).collect()));
                }
                "SHADOWING-IMPORT-FROM" => {
                    let package = indexes.first().copied().ok_or(ObjectError::TypeError)?;
                    shadowing_import_from_clauses
                        .push((package, indexes.into_iter().skip(1).collect()));
                }
                "DOCUMENTATION" => single_option(ctx, &mut documentation_index, &indexes)?,
                "SIZE" => single_option(ctx, &mut size_index, &indexes)?,
                _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown defpackage options instead of ignoring them
            }
        }

        let clause_names = |clauses: &[(usize, Vec<usize>)]| {
            clauses
                .iter()
                .flat_map(|(_, names)| names.iter().copied())
                .collect::<Vec<_>>()
        };
        ensure_disjoint_names(
            ctx,
            &held,
            [
                &shadow_indexes,
                &intern_indexes,
                &clause_names(&import_from_clauses),
                &clause_names(&shadowing_import_from_clauses),
            ],
            &export_indexes,
        )?;

        let name_designator = held_designator_string(ctx, runtime, &mut held, name_index)?;
        let find_existing = held_form(ctx, runtime, &mut held, "FIND-PACKAGE", &[name_designator])?;
        let make_call = held_make_package(
            ctx,
            runtime,
            &mut held,
            name_designator,
            &nickname_indexes,
            documentation_index,
            size_index,
        )?;
        let mut statements = vec![held_form(
            ctx,
            runtime,
            &mut held,
            "OR",
            &[find_existing, make_call],
        )?];

        if !shadow_indexes.is_empty() {
            let shadow_data = held_quoted_names(ctx, runtime, &mut held, &shadow_indexes)?;
            statements.push(held_form(
                ctx,
                runtime,
                &mut held,
                "SHADOW",
                &[shadow_data, find_existing],
            )?);
        }

        for clause in shadowing_import_from_clauses {
            statements.push(held_import(
                ctx,
                runtime,
                &mut held,
                "SHADOWING-IMPORT",
                clause,
                name_designator,
            )?);
        }

        for use_index in use_indexes {
            let use_designator = held_designator_string(ctx, runtime, &mut held, use_index)?;
            let find_used = held_form(ctx, runtime, &mut held, "FIND-PACKAGE", &[use_designator])?;
            statements.push(held_form(
                ctx,
                runtime,
                &mut held,
                "USE-PACKAGE",
                &[find_used, find_existing],
            )?);
        }

        for intern_index in intern_indexes {
            let quoted_intern = held_quote(ctx, runtime, &mut held, intern_index)?;
            statements.push(held_form(
                ctx,
                runtime,
                &mut held,
                "INTERN",
                &[quoted_intern, name_designator],
            )?);
        }

        for clause in import_from_clauses {
            statements.push(held_import(
                ctx,
                runtime,
                &mut held,
                "IMPORT",
                clause,
                name_designator,
            )?);
        }

        if !export_indexes.is_empty() {
            statements.push(held_export(
                ctx,
                runtime,
                &mut held,
                &export_indexes,
                find_existing,
            )?);
        }

        statements.push(find_existing);
        held_form(ctx, runtime, &mut held, "PROGN", &statements)
            .and_then(|index| held_value(&held, index))
    })
}

/// `(IN-PACKAGE name)`.
///
/// Expands to `(SETQ *PACKAGE* (OR (FIND-PACKAGE "NAME") (ERROR ...)))`, where
/// the error is a `PACKAGE-ERROR` about the missing package.
/// The reader-side package switch (so subsequent forms in the same file
/// read package-qualified symbols correctly) is handled syntactically by
/// `ncl-runtime`'s loader; this expansion covers evaluation, including
/// `IN-PACKAGE` forms reached through any other path (`funcall`, nested
/// `progn`, etc).
pub(crate) fn in_package(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut MultipleValues,
) -> Result<Word> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    ncl_object::with_roots(ctx, &parts, |ctx, roots| {
        let mut held = roots.iter().map(|root| **root).collect::<Vec<_>>();
        held_ensure_operator(ctx, runtime, &mut held, "IN-PACKAGE")?;
        let name_index = 1;
        held_value(&held, name_index)?;
        let name_designator = held_designator_string(ctx, runtime, &mut held, name_index)?;
        let find_call = held_form(ctx, runtime, &mut held, "FIND-PACKAGE", &[name_designator])?;
        let error = held_package_error(ctx, runtime, &mut held, name_designator)?;
        let error_call = held_form(ctx, runtime, &mut held, "ERROR", &error)?;
        let selected = held_form(ctx, runtime, &mut held, "OR", &[find_call, error_call])?;
        let variable_index = held_symbol(ctx, runtime, &mut held, "*PACKAGE*")?;
        held_form(ctx, runtime, &mut held, "SETQ", &[variable_index, selected])
            .and_then(|index| held_value(&held, index))
    })
}

pub fn defpackage_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &ncl_object::BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word> {
    let words = (0..args.len())
        .filter_map(|index| args.get(index))
        .collect::<Vec<_>>();
    defpackage(runtime, ctx, &words, values)
}

pub fn in_package_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &ncl_object::BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word> {
    let words = (0..args.len())
        .filter_map(|index| args.get(index))
        .collect::<Vec<_>>();
    in_package(runtime, ctx, &words, values)
}

#[cfg(test)]
#[path = "tests/packaging.rs"]
mod tests;
