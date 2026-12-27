//! The pathname of an opened file names that file whatever the defaults become.

use std::path::Path;

use ncl_lib_pathnames::opened_file;
use ncl_object::{
    BuiltinArgs, FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext,
    Word, make_cons, make_string, set_symbol_value, with_rooted_slice,
};

type Failure = Box<dyn std::error::Error>;

fn text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let word = make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())?;
    HeapRootedWord::new(ctx, word)
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, arguments)
}

fn set_defaults(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    defaults: &str,
) -> Result<(), ObjectError> {
    let defaults = text(ctx, runtime, defaults)?;
    let package = Package::from_word(runtime.ensure_package(ctx, "COMMON-LISP")?);
    let (symbol, _) = package.intern(ctx, runtime, "*DEFAULT-PATHNAME-DEFAULTS*")?;
    set_symbol_value(ctx, symbol, defaults.get())
}

/// Translate every file of the logical host `REL` to one in `directory`.
fn define_host(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    directory: &str,
) -> Result<(), ObjectError> {
    let from = text(ctx, runtime, "*.*")?;
    let to = text(ctx, runtime, &format!("{directory}*.*"))?;
    let host = text(ctx, runtime, "REL")?;
    let rest = make_cons(ctx, runtime, to.get(), Word::NIL)?;
    let pair = make_cons(ctx, runtime, from.get(), rest)?;
    let pairs = make_cons(ctx, runtime, pair, Word::NIL)?;
    let name = "LOGICAL-PATHNAME-TRANSLATIONS-SET";
    call(ctx, runtime, "NCL-EXT", name, &[host.get(), pairs]).map(drop)
}

/// Open `designator` under the defaults `before`, then delete the file under the defaults `after`.
fn open_then_delete(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: &str,
    before: &str,
    after: &str,
) -> Result<(), Failure> {
    set_defaults(ctx, runtime, before)?;
    let designator = text(ctx, runtime, designator)?;
    let (path, pathname) = with_rooted_slice(ctx, &[designator.get()], |ctx, words| {
        opened_file(ctx, runtime, &BuiltinArgs::new(words))
    })?;
    let pathname = HeapRootedWord::new(ctx, pathname)?;
    std::fs::write(path, "opened")?;
    set_defaults(ctx, runtime, after)?;
    call(
        ctx,
        runtime,
        "COMMON-LISP",
        "DELETE-FILE",
        &[pathname.get()],
    )?;
    Ok(())
}

#[test]
fn later_operations_find_the_opened_file() -> Result<(), Failure> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    ncl_lib_pathnames::register(&mut ctx, &runtime)?;

    let root = std::env::temp_dir().join(format!("ncl-opened-file-{}", std::process::id()));
    let current = std::env::current_dir()?;
    let depth = current.components().count();
    // The files are deeper than the current directory, so a relative path that is resolved from
    // the wrong directory cannot reach the root and find the right file by accident.
    let absolute = root.to_string_lossy().into_owned() + &"/d".repeat(depth) + "/";
    let relative = "../".repeat(depth - 1) + absolute.trim_start_matches('/');
    let current = current.to_string_lossy().into_owned() + "/";
    let file = format!("{absolute}sub/x");
    let decoy = format!("{absolute}sub/sub/x");
    std::fs::create_dir_all(format!("{absolute}sub/sub"))?;
    std::fs::write(&decoy, "decoy")?;
    let sub = format!("{relative}sub/");
    define_host(&mut ctx, &runtime, &sub)?;

    let mut wrong = Vec::new();
    for (label, designator, before, after) in [
        ("same relative defaults", "x", &sub, &sub),
        ("changed defaults", "x", &sub, &absolute),
        (
            "relative designator",
            &format!("{sub}x"),
            &current,
            &absolute,
        ),
        ("relative translation", "REL:X", &current, &absolute),
    ] {
        let deleted = open_then_delete(&mut ctx, &runtime, designator, before, after);
        if deleted.is_err() || Path::new(&file).exists() || !Path::new(&decoy).exists() {
            wrong.push(format!("{label}: {deleted:?}"));
        }
    }
    std::fs::remove_dir_all(root)?;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}
