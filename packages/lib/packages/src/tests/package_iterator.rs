use super::*;
use ncl_object::{FunctionObject, Package};
use ncl_packages::{PackageListOperations, PackageOperations};

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    super::super::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<FunctionObject, ObjectError> {
    FunctionObject::try_from(
        runtime
            .function(ctx, "NCL-EXT", name)
            .ok_or(ObjectError::Layout)?,
    )
}

fn keywords(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    names: &[&str],
) -> Result<Word, ObjectError> {
    let keyword = Package::from_word(runtime.ensure_package(ctx, "KEYWORD")?);
    let mut words = Vec::new();
    for name in names {
        words.push(keyword.intern(ctx, runtime, name)?.0);
    }
    let mut list = Word::NIL;
    for word in words.into_iter().rev() {
        list = ncl_object::make_cons(ctx, runtime, word, list)?;
    }
    Ok(list)
}

/// Drain the iterator box into `(symbol-name, accessibility, package-name)` triples.
fn drain(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    state: Word,
) -> Result<Vec<(String, String, String)>, ObjectError> {
    let next = function(ctx, runtime, "%PACKAGE-ITERATOR-NEXT")?;
    let mut entries = Vec::new();
    while runtime.call_builtin(ctx, next, &[state])? != Word::NIL {
        let [more, symbol, status, package] = ctx.values()[..] else {
            return Err(ObjectError::Layout);
        };
        assert_eq!(more, Word::TRUE);
        let package = Package::from_word(package).name(ctx)?;
        entries.push((
            string_designator_text(ctx, symbol)?,
            string_designator_text(ctx, status)?,
            string_designator_text(ctx, package)?,
        ));
    }
    entries.sort();
    Ok(entries)
}

fn triple(symbol: &str, status: &str, package: &str) -> (String, String, String) {
    (symbol.to_owned(), status.to_owned(), package.to_owned())
}

struct Packages {
    exporter: Word,
    user: Word,
}

fn packages(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Packages, ObjectError> {
    let exporter = Package::from_word(runtime.ensure_package(ctx, "WPI-EXPORTER")?);
    let user = Package::from_word(runtime.ensure_package(ctx, "WPI-USER")?);
    let (public_symbol, _) = exporter.intern(ctx, runtime, "EXPORTED")?;
    let public_name = ncl_object::symbol_name(ctx, public_symbol)?;
    exporter.export(ctx, runtime, public_name)?;
    exporter.intern(ctx, runtime, "HIDDEN")?;
    user.use_package(ctx, runtime, exporter.as_word())?;
    user.intern(ctx, runtime, "LOCAL")?;
    Ok(Packages {
        exporter: exporter.as_word(),
        user: user.as_word(),
    })
}

#[test]
fn iterator_reports_each_accessibility_of_one_package() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let packages = packages(&mut ctx, &runtime)?;
    let state = function(&mut ctx, &runtime, "%PACKAGE-ITERATOR-STATE")?;
    for (types, expected) in [
        (
            &["INTERNAL"][..],
            vec![triple("LOCAL", "INTERNAL", "WPI-USER")],
        ),
        (&["EXTERNAL"][..], vec![]),
        (
            &["INHERITED"][..],
            vec![triple("EXPORTED", "INHERITED", "WPI-USER")],
        ),
        (
            &["INTERNAL", "EXTERNAL", "INHERITED"][..],
            vec![
                triple("EXPORTED", "INHERITED", "WPI-USER"),
                triple("LOCAL", "INTERNAL", "WPI-USER"),
            ],
        ),
    ] {
        let types = keywords(&mut ctx, &runtime, types)?;
        let iterator = runtime.call_builtin(&mut ctx, state, &[packages.user, types])?;
        assert_eq!(drain(&mut ctx, &runtime, iterator)?, expected);
    }
    Ok(())
}

#[test]
fn iterator_accepts_a_package_list_and_designators() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let packages = packages(&mut ctx, &runtime)?;
    let state = function(&mut ctx, &runtime, "%PACKAGE-ITERATOR-STATE")?;
    let types = keywords(&mut ctx, &runtime, &["INTERNAL", "EXTERNAL"])?;

    let both = ncl_object::make_cons(&mut ctx, &runtime, packages.user, Word::NIL)?;
    let both = ncl_object::make_cons(&mut ctx, &runtime, packages.exporter, both)?;
    let iterator = runtime.call_builtin(&mut ctx, state, &[both, types])?;
    assert_eq!(
        drain(&mut ctx, &runtime, iterator)?,
        vec![
            triple("EXPORTED", "EXTERNAL", "WPI-EXPORTER"),
            triple("HIDDEN", "INTERNAL", "WPI-EXPORTER"),
            triple("LOCAL", "INTERNAL", "WPI-USER"),
        ]
    );

    let name = ncl_object::make_string(
        &mut ctx,
        &runtime,
        &"WPI-EXPORTER".chars().collect::<Vec<_>>(),
    )?;
    let iterator = runtime.call_builtin(&mut ctx, state, &[name, types])?;
    assert_eq!(drain(&mut ctx, &runtime, iterator)?.len(), 2);

    let iterator = runtime.call_builtin(&mut ctx, state, &[Word::NIL, types])?;
    assert_eq!(drain(&mut ctx, &runtime, iterator)?, vec![]);
    Ok(())
}

#[test]
fn iterator_rejects_invalid_arguments() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let packages = packages(&mut ctx, &runtime)?;
    let state = function(&mut ctx, &runtime, "%PACKAGE-ITERATOR-STATE")?;
    let internal = keywords(&mut ctx, &runtime, &["INTERNAL"])?;
    let unknown = keywords(&mut ctx, &runtime, &["BOGUS"])?;
    let missing = ncl_object::make_string(
        &mut ctx,
        &runtime,
        &"NO-SUCH-PACKAGE".chars().collect::<Vec<_>>(),
    )?;
    for arguments in [
        [packages.user, Word::NIL],
        [packages.user, unknown],
        [packages.user, Word::fixnum(1)],
        [missing, internal],
        [Word::fixnum(1), internal],
    ] {
        assert_eq!(
            runtime.call_builtin(&mut ctx, state, &arguments),
            Err(ObjectError::TypeError),
            "{arguments:?}"
        );
    }
    Ok(())
}

#[test]
fn next_rejects_a_malformed_box() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let next = function(&mut ctx, &runtime, "%PACKAGE-ITERATOR-NEXT")?;
    let short_entry = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    let entries = ncl_object::make_cons(&mut ctx, &runtime, short_entry, Word::NIL)?;
    let state = ncl_object::make_cons(&mut ctx, &runtime, entries, Word::NIL)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, next, &[state]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, next, &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
