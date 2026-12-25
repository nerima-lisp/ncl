use super::*;
use crate::form::{list, symbol};

fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    adapter: ncl_object::RustBuiltin,
    input: Word,
) -> Result<Word> {
    let input_args = [input];
    let args = ncl_object::BuiltinArgs::new(&input_args);
    adapter(ctx, runtime, &args, &mut MultipleValues::new())
}

fn head(ctx: &mut ThreadContext, form: Word) -> Result<Word> {
    crate::form::elements(ctx, form)?
        .first()
        .copied()
        .ok_or(ObjectError::TypeError)
}

#[test]
fn defpackage_expands_to_progn_of_creation_use_shadow_and_export() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "CL-BENCH")?;
    let use_clause = {
        let use_head = symbol(&mut ctx, &runtime, "USE")?;
        let cl = symbol(&mut ctx, &runtime, "CL")?;
        list(&mut ctx, &runtime, &[use_head, cl])?
    };
    let export_clause = {
        let export_head = symbol(&mut ctx, &runtime, "EXPORT")?;
        let bench_run = symbol(&mut ctx, &runtime, "BENCH-RUN")?;
        list(&mut ctx, &runtime, &[export_head, bench_run])?
    };
    let form = list(
        &mut ctx,
        &runtime,
        &[defpackage, name, use_clause, export_clause],
    )?;

    let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form)?;
    assert_eq!(
        head(&mut ctx, expansion)?,
        symbol(&mut ctx, &runtime, "PROGN")?
    );
    let elements = crate::form::elements(&mut ctx, expansion)?;
    // PROGN, OR-creation, USE-PACKAGE, EXPORT, and the trailing FIND-PACKAGE.
    assert_eq!(elements.len(), 5);
    let statements = &elements[1..];
    assert_eq!(
        head(&mut ctx, statements[0])?,
        symbol(&mut ctx, &runtime, "OR")?
    );
    assert_eq!(
        head(&mut ctx, statements[1])?,
        symbol(&mut ctx, &runtime, "USE-PACKAGE")?
    );
    assert_eq!(
        head(&mut ctx, statements[2])?,
        symbol(&mut ctx, &runtime, "EXPORT")?
    );
    assert_eq!(
        head(&mut ctx, statements[3])?,
        symbol(&mut ctx, &runtime, "FIND-PACKAGE")?
    );
    Ok(())
}

fn conses(ctx: &mut ThreadContext, form: Word) -> Result<usize> {
    if !form.is_cons() {
        return Ok(0);
    }
    let elements = crate::form::elements(ctx, form)?;
    let mut count = elements.len();
    for element in elements {
        count += conses(ctx, element)?;
    }
    Ok(count)
}

/// Code repeated for every name makes the compiler's cost grow faster than the
/// number of names, so another name may add only its element of a quoted list.
#[test]
fn defpackage_adds_one_cons_per_name() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let options: &[&[&str]] = &[
        &["NICKNAMES"],
        &["SHADOW"],
        &["EXPORT"],
        &["IMPORT-FROM", "COMMON-LISP"],
        &["SHADOWING-IMPORT-FROM", "COMMON-LISP"],
    ];
    let mut size = |option: &[&str], count: usize| -> Result<usize> {
        let mut clause = Vec::new();
        for text in option {
            clause.push(symbol(&mut ctx, &runtime, text)?);
        }
        for index in 0..count {
            clause.push(symbol(&mut ctx, &runtime, &format!("NAME-{index}"))?);
        }
        let clause = list(&mut ctx, &runtime, &clause)?;
        let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
        let name = symbol(&mut ctx, &runtime, "MANY-NAMES")?;
        let form = list(&mut ctx, &runtime, &[defpackage, name, clause])?;
        let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form)?;
        conses(&mut ctx, expansion)
    };
    for option in options {
        assert_eq!(size(option, 50)? - size(option, 1)?, 49, "{option:?}");
    }
    Ok(())
}

#[test]
fn defpackage_exports_one_quoted_list_of_names() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "QUOTED")?;
    let option = symbol(&mut ctx, &runtime, "EXPORT")?;
    let first = symbol(&mut ctx, &runtime, "FIRST-NAME")?;
    let second = symbol(&mut ctx, &runtime, "SECOND-NAME")?;
    let clause = list(&mut ctx, &runtime, &[option, first, second])?;
    let form = list(&mut ctx, &runtime, &[defpackage, name, clause])?;

    let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form)?;
    let statements = crate::form::elements(&mut ctx, expansion)?;
    let export = crate::form::elements(&mut ctx, statements[2])?;
    assert_eq!(export[0], option);
    let mapcar = crate::form::elements(&mut ctx, export[1])?;
    assert_eq!(mapcar[0], symbol(&mut ctx, &runtime, "MAPCAR")?);
    let quoted = crate::form::elements(&mut ctx, mapcar[2])?;
    assert_eq!(quoted[0], symbol(&mut ctx, &runtime, "QUOTE")?);
    let names = crate::form::elements(&mut ctx, quoted[1])?
        .into_iter()
        .map(|name| designator_text(&ctx, name))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(names, ["FIRST-NAME", "SECOND-NAME"]);
    Ok(())
}

#[test]
fn defpackage_rejects_unknown_options() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "CL-TEST")?;
    let bad_clause = {
        let head = symbol(&mut ctx, &runtime, "BOGUS")?;
        let text = symbol(&mut ctx, &runtime, "IGNORED")?;
        list(&mut ctx, &runtime, &[head, text])?
    };
    let form = list(&mut ctx, &runtime, &[defpackage, name, bad_clause])?;
    assert_eq!(
        expand(&mut ctx, &runtime, defpackage_adapter, form),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn defpackage_expands_clhs_package_clauses() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "CLHS-CLAUSES")?;
    let clause = |ctx: &mut ThreadContext, head: &str, args: &[Word]| -> Result<Word> {
        let mut values = vec![symbol(ctx, &runtime, head)?];
        values.extend_from_slice(args);
        list(ctx, &runtime, &values)
    };
    let source = symbol(&mut ctx, &runtime, "COMMON-LISP")?;
    let imported = symbol(&mut ctx, &runtime, "CAR")?;
    let shadowed = symbol(&mut ctx, &runtime, "CDR")?;
    let interned = symbol(&mut ctx, &runtime, "LOCAL")?;
    let documentation =
        ncl_object::make_string(&mut ctx, &runtime, &"docs".chars().collect::<Vec<_>>())?;
    let size = Word::fixnum(32);
    let import_from = clause(&mut ctx, "IMPORT-FROM", &[source, imported])?;
    let shadowing_import_from = clause(&mut ctx, "SHADOWING-IMPORT-FROM", &[source, shadowed])?;
    let intern = clause(&mut ctx, "INTERN", &[interned])?;
    let documentation_clause = clause(&mut ctx, "DOCUMENTATION", &[documentation])?;
    let size_clause = clause(&mut ctx, "SIZE", &[size])?;
    let form = list(
        &mut ctx,
        &runtime,
        &[
            defpackage,
            name,
            import_from,
            shadowing_import_from,
            intern,
            documentation_clause,
            size_clause,
        ],
    )?;

    let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form)?;
    let elements = crate::form::elements(&mut ctx, expansion)?;
    let statements = &elements[1..];
    assert_eq!(
        head(&mut ctx, statements[0])?,
        symbol(&mut ctx, &runtime, "OR")?
    );

    let make_package = crate::form::elements(&mut ctx, statements[0])?[2];
    let make_package = crate::form::elements(&mut ctx, make_package)?;
    assert_eq!(make_package.len(), 6);
    assert_eq!(designator_text(&ctx, make_package[2])?, "DOCUMENTATION");
    assert_eq!(designator_text(&ctx, make_package[4])?, "SIZE");

    let statement_heads = statements
        .iter()
        .map(|statement| head(&mut ctx, *statement))
        .collect::<Result<Vec<_>>>()?;
    let expected = ["OR", "SHADOWING-IMPORT", "INTERN", "IMPORT", "FIND-PACKAGE"];
    assert_eq!(statement_heads.len(), expected.len());
    for (actual, expected) in statement_heads.iter().zip(expected) {
        assert_eq!(*actual, symbol(&mut ctx, &runtime, expected)?);
    }
    Ok(())
}

/// CLHS DEFPACKAGE applies `:shadow` and `:shadowing-import-from` before
/// `:use`; the reverse order makes `:use` of two packages that export the same
/// name signal a conflict the shadowing options were meant to resolve.
#[test]
fn defpackage_applies_shadowing_options_before_use_whatever_the_clause_order() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "ORDERED")?;
    let clause = |ctx: &mut ThreadContext, head: &str, args: &[&str]| -> Result<Word> {
        let mut values = vec![symbol(ctx, &runtime, head)?];
        for arg in args {
            values.push(symbol(ctx, &runtime, arg)?);
        }
        list(ctx, &runtime, &values)
    };
    let clauses = [
        clause(&mut ctx, "EXPORT", &["EXPORTED"])?,
        clause(&mut ctx, "IMPORT-FROM", &["SOURCE", "IMPORTED"])?,
        clause(&mut ctx, "INTERN", &["LOCAL"])?,
        clause(&mut ctx, "USE", &["FIRST", "SECOND"])?,
        clause(&mut ctx, "SHADOWING-IMPORT-FROM", &["FIRST", "CONFLICT"])?,
        clause(&mut ctx, "SHADOW", &["SHADOWED"])?,
    ];
    let mut values = vec![defpackage, name];
    values.extend(clauses);
    let form = list(&mut ctx, &runtime, &values)?;

    let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form)?;
    let elements = crate::form::elements(&mut ctx, expansion)?;
    let statement_heads = elements[1..]
        .iter()
        .map(|statement| head(&mut ctx, *statement))
        .collect::<Result<Vec<_>>>()?;
    let expected = [
        "OR",
        "SHADOW",
        "SHADOWING-IMPORT",
        "USE-PACKAGE",
        "USE-PACKAGE",
        "INTERN",
        "IMPORT",
        "EXPORT",
        "FIND-PACKAGE",
    ];
    assert_eq!(statement_heads.len(), expected.len());
    for (actual, expected) in statement_heads.iter().zip(expected) {
        assert_eq!(*actual, symbol(&mut ctx, &runtime, expected)?);
    }
    Ok(())
}

#[test]
fn in_package_expands_to_setq_of_star_package_star() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let in_package = symbol(&mut ctx, &runtime, "IN-PACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "CL-BENCH")?;
    let form = list(&mut ctx, &runtime, &[in_package, name])?;
    let expansion = expand(&mut ctx, &runtime, in_package_adapter, form)?;
    assert_eq!(
        head(&mut ctx, expansion)?,
        symbol(&mut ctx, &runtime, "SETQ")?
    );
    let parts = crate::form::elements(&mut ctx, expansion)?;
    assert_eq!(
        parts.get(1).copied(),
        Some(symbol(&mut ctx, &runtime, "*PACKAGE*")?)
    );
    Ok(())
}

/// Every `held_*` helper allocates while other, already-built sub-forms are
/// still needed. Under `gc_stress` (a collection before every allocation)
/// and `strict_forwarding` (panic on a stale, unforwarded `Word`), a form
/// this size exercises many held-vector growth/refresh cycles.
///
/// The input form itself is built with `gc_stress` off (building it is not
/// under test, and building composite forms one un-rooted local at a time,
/// as this test does, is itself an example of the anti-pattern the rooting
/// rules ban); the stress flags are only turned on around the call that
/// exercises `packaging.rs`'s `held_*` helpers.
#[test]
fn defpackage_survives_gc_stress_and_strict_forwarding() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let defpackage = symbol(&mut ctx, &runtime, "DEFPACKAGE")?;
    let name = symbol(&mut ctx, &runtime, "STRESS-PACKAGE")?;
    let use_clause = {
        let mut items = vec![symbol(&mut ctx, &runtime, "USE")?];
        items.push(symbol(&mut ctx, &runtime, "CL")?);
        list(&mut ctx, &runtime, &items)?
    };
    let nicknames_clause = {
        let mut items = vec![symbol(&mut ctx, &runtime, "NICKNAMES")?];
        for index in 0..4 {
            items.push(symbol(&mut ctx, &runtime, &format!("STRESS-NICK-{index}"))?);
        }
        list(&mut ctx, &runtime, &items)?
    };
    let shadow_clause = {
        let mut items = vec![symbol(&mut ctx, &runtime, "SHADOW")?];
        for index in 0..4 {
            items.push(symbol(
                &mut ctx,
                &runtime,
                &format!("STRESS-SHADOW-{index}"),
            )?);
        }
        list(&mut ctx, &runtime, &items)?
    };
    let export_clause = {
        let mut items = vec![symbol(&mut ctx, &runtime, "EXPORT")?];
        for index in 0..8 {
            items.push(symbol(
                &mut ctx,
                &runtime,
                &format!("STRESS-EXPORT-{index}"),
            )?);
        }
        list(&mut ctx, &runtime, &items)?
    };
    let mut form = list(
        &mut ctx,
        &runtime,
        &[
            defpackage,
            name,
            use_clause,
            nicknames_clause,
            shadow_clause,
            export_clause,
        ],
    )?;

    let form_token = ncl_object::push_root(&mut ctx, &mut form);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let expansion = expand(&mut ctx, &runtime, defpackage_adapter, form);
    ctx.set_gc_stress(false);
    assert!(ncl_object::pop_root(&mut ctx, form_token));
    let expansion = expansion?;
    assert_eq!(
        head(&mut ctx, expansion)?,
        symbol(&mut ctx, &runtime, "PROGN")?
    );
    Ok(())
}
