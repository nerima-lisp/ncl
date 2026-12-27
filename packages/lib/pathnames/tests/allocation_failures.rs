//! Failures injected into pathname registration, builtins, and their runtime tables.

use ncl_object::{
    BuiltinArgs, FunctionObject, HeapRootedWord, MultipleValues, ObjectError, Package, Runtime,
    StorageCondition, ThreadContext, Word, make_cons, make_string, set_symbol_value,
    with_rooted_slice,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; registration is the longest at a few allocations per builtin.
const ALLOCATION_LIMIT: usize = 8192;

#[derive(Clone, Copy, Debug)]
enum Argument<'a> {
    Text(&'a str),
    Keyword(&'a str),
    Logical(&'a str),
}

use Argument::{Keyword, Logical, Text};

type Case<'a> = (&'a str, &'a str, &'a [Argument<'a>]);

fn without_pathnames() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

/// A runtime whose logical host `SWEEP` translates to `/sweep/`.
fn with_logical_host() -> Result<(Runtime, ThreadContext), ObjectError> {
    let (runtime, mut ctx) = without_pathnames()?;
    ncl_lib_pathnames::register(&mut ctx, &runtime)?;
    let from = text(&runtime, &mut ctx, "**;*.*")?;
    let to = text(&runtime, &mut ctx, "/sweep/**/*.*")?;
    let rest = make_cons(&mut ctx, &runtime, to.get(), Word::NIL)?;
    let pair = make_cons(&mut ctx, &runtime, from.get(), rest)?;
    let pairs = make_cons(&mut ctx, &runtime, pair, Word::NIL)?;
    let pairs = HeapRootedWord::new(&ctx, pairs)?;
    let host = text(&runtime, &mut ctx, "SWEEP")?;
    let set = function(
        &runtime,
        &mut ctx,
        "NCL-EXT",
        "LOGICAL-PATHNAME-TRANSLATIONS-SET",
    )?;
    runtime.call_builtin(&mut ctx, set, &[host.get(), pairs.get()])?;
    Ok((runtime, ctx))
}

fn function(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<FunctionObject, ObjectError> {
    let word = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    FunctionObject::try_from(word)
}

fn text(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    value: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let word = make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())?;
    HeapRootedWord::new(ctx, word)
}

fn symbol(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, package)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn root_arguments(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    arguments: &[Argument<'_>],
) -> Result<Vec<HeapRootedWord>, ObjectError> {
    arguments
        .iter()
        .map(|argument| match argument {
            Text(value) => text(runtime, ctx, value),
            Keyword(name) => {
                let word = symbol(runtime, ctx, "KEYWORD", name)?;
                HeapRootedWord::new(ctx, word)
            }
            Logical(value) => {
                let namestring = text(runtime, ctx, value)?;
                let convert = function(runtime, ctx, "COMMON-LISP", "LOGICAL-PATHNAME")?;
                let word = runtime.call_builtin(ctx, convert, &[namestring.get()])?;
                HeapRootedWord::new(ctx, word)
            }
        })
        .collect()
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
    arguments: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let callee = function(runtime, ctx, package, name)?;
    let words = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    runtime.call_builtin(ctx, callee, &words)
}

/// Run `attempt` with every allocation after the first `count` failing once.
fn with_failure<T>(
    ctx: &mut ThreadContext,
    count: usize,
    attempt: impl FnOnce(&mut ThreadContext) -> Result<T, ObjectError>,
) -> Result<Result<T, ObjectError>, ObjectError> {
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = attempt(ctx);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    Ok(result)
}

/// Fail each allocation of `attempt` in turn and return how many there were.
///
/// Every step takes a fresh runtime from `setup`. An attempt interns symbols, so reusing one
/// runtime would shift the later allocations and skip some of them.
fn sweep(
    label: &str,
    setup: impl Fn() -> Result<(Runtime, ThreadContext), ObjectError>,
    attempt: impl Fn(
        &Runtime,
        &mut ThreadContext,
        usize,
    ) -> Result<Result<(), ObjectError>, ObjectError>,
) -> Result<usize, ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = setup()?;
        match attempt(&runtime, &mut ctx, count)? {
            Ok(()) => return Ok(count),
            Err(error) => assert_eq!(error, EXHAUSTED, "{label} at allocation {count}"),
        }
    }
    panic!("{label} never succeeded");
}

fn sweep_builtins(cases: &[Case<'_>]) -> Result<(), ObjectError> {
    for (package, name, arguments) in cases {
        let allocations = sweep(name, with_logical_host, |runtime, ctx, count| {
            let words = root_arguments(runtime, ctx, arguments)?;
            with_failure(ctx, count, |ctx| {
                call(runtime, ctx, package, name, &words).map(drop)
            })
        })?;
        assert!(allocations > 0, "{name} {arguments:?} allocates nothing");
    }
    Ok(())
}

#[test]
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let allocations = sweep("registration", without_pathnames, |runtime, ctx, count| {
        with_failure(ctx, count, |ctx| ncl_lib_pathnames::register(ctx, runtime))
    })?;
    assert!(allocations > 0);
    Ok(())
}

#[test]
fn physical_operations_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_builtins(&[
        ("COMMON-LISP", "PATHNAME", &[Text("/a/b.c")]),
        ("COMMON-LISP", "NAMESTRING", &[Text("/a/b.c")]),
        ("COMMON-LISP", "COMPILE-FILE-PATHNAME", &[Text("b.lisp")]),
        ("COMMON-LISP", "MERGE-PATHNAMES", &[Text("b")]),
        ("COMMON-LISP", "MERGE-PATHNAMES", &[Text("b"), Text("/a/")]),
        ("COMMON-LISP", "PROBE-FILE", &[Text("/")]),
        ("COMMON-LISP", "TRUENAME", &[Text("/")]),
        ("COMMON-LISP", "DIRECTORY", &[Text("/")]),
        (
            "COMMON-LISP",
            "PATHNAME-DIRECTORY",
            &[Text("/a/*/**/../b.c")],
        ),
        ("COMMON-LISP", "PATHNAME-DIRECTORY", &[Text("a/b.c")]),
        ("COMMON-LISP", "ENSURE-DIRECTORIES-EXIST", &[Text("/x")]),
        ("COMMON-LISP", "ENOUGH-NAMESTRING", &[Text("/a/b.c")]),
        (
            "COMMON-LISP",
            "TRANSLATE-LOGICAL-PATHNAME",
            &[Text("/a/b.c")],
        ),
        (
            "COMMON-LISP",
            "TRANSLATE-PATHNAME",
            &[Text("/a/b.c"), Text("/a/*.c"), Text("/z/*.o")],
        ),
    ])
}

#[test]
fn logical_operations_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_builtins(&[
        ("COMMON-LISP", "LOGICAL-PATHNAME", &[Text("SWEEP:A;B.C")]),
        ("COMMON-LISP", "LOGICAL-PATHNAME", &[Text("SWEEP:A;B.C.*")]),
        (
            "COMMON-LISP",
            "LOGICAL-PATHNAME",
            &[Text("SWEEP:A;B.C.9223372036854775808")],
        ),
        (
            "COMMON-LISP",
            "LOGICAL-PATHNAME",
            &[Text("SWEEP:A;B.C.99999999999999999999")],
        ),
        (
            "COMMON-LISP",
            "LOGICAL-PATHNAME-TRANSLATIONS",
            &[Text("SWEEP")],
        ),
        (
            "NCL-EXT",
            "LOGICAL-PATHNAME-TRANSLATIONS-SET",
            &[Text("OTHER"), Text("anything")],
        ),
        (
            "COMMON-LISP",
            "LOAD-LOGICAL-PATHNAME-TRANSLATIONS",
            &[Text("SWEEP")],
        ),
        (
            "COMMON-LISP",
            "TRANSLATE-LOGICAL-PATHNAME",
            &[Text("SWEEP:A;B.C")],
        ),
        (
            "COMMON-LISP",
            "TRANSLATE-LOGICAL-PATHNAME",
            &[Logical("SWEEP:A;B.C")],
        ),
        (
            "COMMON-LISP",
            "TRANSLATE-PATHNAME",
            &[
                Text("SWEEP:A;B.C"),
                Text("SWEEP:A;*.C"),
                Text("SWEEP:Z;*.O"),
            ],
        ),
        ("COMMON-LISP", "ENOUGH-NAMESTRING", &[Text("SWEEP:A;B.C")]),
        (
            "COMMON-LISP",
            "ENOUGH-NAMESTRING",
            &[Text("/a/b.c"), Text("SWEEP:A;")],
        ),
        (
            "COMMON-LISP",
            "PATHNAME-MATCH-P",
            &[Text("SWEEP:A;B.C"), Text("SWEEP:A;*.C")],
        ),
        (
            "COMMON-LISP",
            "WILD-PATHNAME-P",
            &[Text("SWEEP:A;*.C"), Keyword("NAME")],
        ),
    ])
}

#[test]
fn logical_designators_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep_builtins(&[
        ("COMMON-LISP", "PATHNAME", &[Text("SWEEP:A;B.C")]),
        ("COMMON-LISP", "NAMESTRING", &[Logical("SWEEP:A;B.C")]),
        ("COMMON-LISP", "PATHNAME-VERSION", &[Text("SWEEP:A;B.C.*")]),
        ("COMMON-LISP", "PROBE-FILE", &[Text("SWEEP:A;B.C")]),
        (
            "COMMON-LISP",
            "COMPILE-FILE-PATHNAME",
            &[Logical("SWEEP:A;B.LISP")],
        ),
        (
            "COMMON-LISP",
            "MAKE-PATHNAME",
            &[
                Keyword("NAME"),
                Text("Z"),
                Keyword("DEFAULTS"),
                Logical("SWEEP:A;B.C"),
            ],
        ),
        (
            "COMMON-LISP",
            "MERGE-PATHNAMES",
            &[Text("b"), Logical("SWEEP:A;B.C")],
        ),
        (
            "COMMON-LISP",
            "MERGE-PATHNAMES",
            &[Logical("SWEEP:Z"), Logical("SWEEP:A;B.C")],
        ),
    ])
}

#[test]
fn renaming_reports_each_failed_allocation() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-rename-{}.txt", std::process::id()));
    std::fs::write(&path, "x")?;
    let name = path.to_string_lossy().into_owned();
    // Renaming a file to itself leaves it in place for the next step of the sweep.
    let result = sweep_builtins(&[(
        "COMMON-LISP",
        "RENAME-FILE",
        &[Text(name.as_str()), Text(name.as_str())],
    )]);
    std::fs::remove_file(path)?;
    Ok(result?)
}

#[test]
fn naming_an_opened_file_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for argument in [Text("x"), Text("/x"), Logical("SWEEP:X")] {
        let allocations = sweep("opened file", with_logical_host, |runtime, ctx, count| {
            let words = root_arguments(runtime, ctx, &[argument])?;
            let words = words.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
            with_rooted_slice(ctx, &words, |ctx, words| {
                with_failure(ctx, count, |ctx| {
                    ncl_lib_pathnames::opened_file(ctx, runtime, &BuiltinArgs::new(words)).map(drop)
                })
            })
        })?;
        assert!(allocations > 0, "{argument:?} allocates nothing");
    }
    Ok(())
}

#[test]
fn the_translations_place_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let allocations = sweep("place", with_logical_host, |runtime, ctx, count| {
        let host = text(runtime, ctx, "SWEEP")?;
        let operator = symbol(runtime, ctx, "COMMON-LISP", "LOGICAL-PATHNAME-TRANSLATIONS")?;
        let expander = runtime
            .place_expander(ctx, operator)?
            .ok_or(ObjectError::UndefinedFunction)?;
        assert_eq!(
            expander(ctx, runtime, &[]).map(drop),
            Err(ObjectError::TypeError)
        );
        with_failure(ctx, count, |ctx| {
            expander(ctx, runtime, &[host.get()]).map(drop)
        })
    })?;
    assert!(allocations > 0);
    Ok(())
}

#[test]
fn verbose_output_needs_write_line() -> Result<(), Box<dyn std::error::Error>> {
    let (runtime, mut ctx) = with_logical_host()?;
    let root = std::env::temp_dir().join(format!("ncl-verbose-{}", std::process::id()));
    let path = root.join("made").join("f").to_string_lossy().into_owned();
    let words = root_arguments(
        &runtime,
        &mut ctx,
        &[Text(path.as_str()), Keyword("VERBOSE"), Text("yes")],
    )?;
    let ensure = |ctx: &mut ThreadContext| {
        call(
            &runtime,
            ctx,
            "COMMON-LISP",
            "ENSURE-DIRECTORIES-EXIST",
            &words,
        )
    };
    let exhausted = with_failure(&mut ctx, 0, ensure)?;
    std::fs::remove_dir_all(&root)?;
    let undefined = ensure(&mut ctx);
    std::fs::remove_dir_all(&root)?;
    assert_eq!(exhausted, Err(EXHAUSTED));
    assert_eq!(undefined, Err(ObjectError::UndefinedFunction));
    Ok(())
}

#[test]
fn a_registry_that_is_no_hash_table_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = with_logical_host()?;
    let registry = symbol(
        &runtime,
        &mut ctx,
        "NCL-EXT",
        "*LOGICAL-PATHNAME-TRANSLATIONS*",
    )?;
    set_symbol_value(&mut ctx, registry, Word::NIL)?;
    let cases: [Case<'_>; 5] = [
        (
            "COMMON-LISP",
            "LOGICAL-PATHNAME-TRANSLATIONS",
            &[Text("SWEEP")],
        ),
        (
            "NCL-EXT",
            "LOGICAL-PATHNAME-TRANSLATIONS-SET",
            &[Text("SWEEP"), Text("x")],
        ),
        (
            "COMMON-LISP",
            "LOAD-LOGICAL-PATHNAME-TRANSLATIONS",
            &[Text("SWEEP")],
        ),
        ("COMMON-LISP", "LOGICAL-PATHNAME", &[Text("SWEEP:A;B.C")]),
        ("COMMON-LISP", "WILD-PATHNAME-P", &[Text("SWEEP:A;B.C")]),
    ];
    for (package, name, arguments) in cases {
        let words = root_arguments(&runtime, &mut ctx, arguments)?;
        assert_eq!(
            call(&runtime, &mut ctx, package, name, &words),
            Err(ObjectError::Layout),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn a_missing_package_is_an_error() -> Result<(), ObjectError> {
    let cases: [(&str, &str, &[Argument<'_>], ObjectError); 5] = [
        (
            "NCL-EXT",
            "LOGICAL-PATHNAME-TRANSLATIONS",
            &[Text("SWEEP")],
            ObjectError::Layout,
        ),
        (
            "KEYWORD",
            "MERGE-PATHNAMES",
            &[Text("a"), Text("/b/")],
            ObjectError::Layout,
        ),
        (
            "KEYWORD",
            "MERGE-PATHNAMES",
            &[Text("a"), Text("/b/"), Keyword("NEWEST")],
            ObjectError::TypeError,
        ),
        (
            "COMMON-LISP",
            "MERGE-PATHNAMES",
            &[Text("a")],
            ObjectError::Layout,
        ),
        (
            "COMMON-LISP",
            "COMPILE-FILE-PATHNAME",
            &[Text("a")],
            ObjectError::Layout,
        ),
    ];
    for (package, name, arguments, expected) in cases {
        let (runtime, mut ctx) = with_logical_host()?;
        let words = root_arguments(&runtime, &mut ctx, arguments)?;
        let registered = text(&runtime, &mut ctx, package)?;
        assert!(runtime.unregister_package_name(&mut ctx, registered.get())?);
        assert_eq!(
            call(&runtime, &mut ctx, "COMMON-LISP", name, &words),
            Err(expected),
            "{name} without {package}"
        );
    }
    Ok(())
}

#[test]
fn other_instances_are_not_pathname_designators() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = without_pathnames()?;
    let class = ncl_conditions::condition_class(&mut ctx, &runtime, "SIMPLE-ERROR")
        .ok_or(ObjectError::Layout)?;
    let instance = ncl_conditions::make_condition(&mut ctx, &runtime, class, &[])
        .map_err(|_| ObjectError::Layout)?;
    let instance = HeapRootedWord::new(&ctx, instance)?;
    assert_eq!(
        ncl_lib_pathnames::path_from_word(&mut ctx, &runtime, instance.get()),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        ncl_lib_pathnames::namestring_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[instance.get()]),
            &mut MultipleValues::new(),
        ),
        Err(ObjectError::TypeError)
    );
    let relative = text(&runtime, &mut ctx, "a")?;
    assert!(
        ncl_lib_pathnames::resolve_pathname(&mut ctx, &runtime, relative.get()).is_err(),
        "no default pathname is bound"
    );
    Ok(())
}

#[test]
fn a_missing_argument_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = with_logical_host()?;
    assert!(
        ncl_lib_pathnames::namestring_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[]),
            &mut MultipleValues::new(),
        )
        .is_err()
    );
    Ok(())
}
