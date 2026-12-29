//! Failures injected into the allocations of stream builtins and of the errors they report.

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, StorageCondition, ThreadContext,
    Word, make_cons, make_string,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; the longest one here is far shorter.
const ALLOCATION_LIMIT: usize = 512;

/// An argument to build before allocations start to fail.
#[derive(Clone, Copy, Debug)]
enum Argument<'a> {
    Nil,
    True,
    Fixnum(i64),
    Text(&'a str),
    Keyword(&'a str),
    /// `(name bits)`, a Common Lisp type specifier.
    Width(&'a str, i64),
    /// The result of a call.
    Call(&'a str, &'a [Self]),
}

use Argument::{Call, Fixnum, Keyword, Nil, Text, True, Width};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_streams::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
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

fn build(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    argument: &Argument<'_>,
) -> Result<HeapRootedWord, ObjectError> {
    let word = match argument {
        Nil => Word::NIL,
        True => Word::TRUE,
        Fixnum(value) => Word::fixnum(*value),
        Text(text) => make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?,
        Keyword(name) => symbol(runtime, ctx, "KEYWORD", name)?,
        Width(name, bits) => {
            let rest = make_cons(ctx, runtime, Word::fixnum(*bits), Word::NIL)?;
            let rest = HeapRootedWord::new(ctx, rest)?;
            let name = symbol(runtime, ctx, "COMMON-LISP", name)?;
            make_cons(ctx, runtime, name, rest.get())?
        }
        Call(name, arguments) => {
            let arguments = build_all(runtime, ctx, arguments)?;
            call(runtime, ctx, name, &arguments)?
        }
    };
    HeapRootedWord::new(ctx, word)
}

fn build_all(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    arguments: &[Argument<'_>],
) -> Result<Vec<HeapRootedWord>, ObjectError> {
    arguments
        .iter()
        .map(|argument| build(runtime, ctx, argument))
        .collect()
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let words = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    runtime.call_builtin(ctx, function, &words)
}

/// Fail each allocation of a call in turn, then return what the call does when none fails.
///
/// Every step takes a fresh runtime, because a call interns symbols that later calls reuse.
fn sweep(name: &str, arguments: &[Argument<'_>]) -> Result<Result<(), ObjectError>, ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = setup()?;
        let words = build_all(&runtime, &mut ctx, arguments)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = call(&runtime, &mut ctx, name, &words).map(drop);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result != Err(EXHAUSTED) {
            assert!(count > 0, "{name} {arguments:?} allocates nothing");
            return Ok(result);
        }
    }
    panic!("{name} {arguments:?} never finished");
}

#[test]
fn opening_and_reading_report_each_failed_allocation() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-stream-sweep-{}", std::process::id()));
    std::fs::write(&path, [0xff; 16])?;
    let name = path.to_string_lossy().into_owned();
    let wide: &[Argument<'_>] = &[
        Text(&name),
        Keyword("ELEMENT-TYPE"),
        Width("UNSIGNED-BYTE", 128),
    ];
    let cases: [(&str, &[Argument<'_>]); 5] = [
        ("OPEN", wide),
        (
            "OPEN",
            &[Text(&name), Keyword("DIRECTION"), Keyword("PROBE")],
        ),
        ("READ-BYTE", &[Call("OPEN", wide)]),
        ("MAKE-STRING-OUTPUT-STREAM", &[Keyword("ELEMENT-TYPE"), Nil]),
        (
            "PEEK-CHAR",
            &[True, Call("MAKE-STRING-INPUT-STREAM", &[Text(" a")])],
        ),
    ];
    let results = cases.map(|(builtin, arguments)| sweep(builtin, arguments));
    std::fs::remove_file(&path)?;
    for (result, (builtin, _)) in results.into_iter().zip(cases) {
        assert_eq!(result?, Ok(()), "{builtin}");
    }
    Ok(())
}

#[test]
fn argument_errors_report_each_failed_allocation() -> Result<(), ObjectError> {
    let output: Argument<'_> = Call("MAKE-STRING-OUTPUT-STREAM", &[]);
    let input: Argument<'_> = Call("MAKE-STRING-INPUT-STREAM", &[Text("abc")]);
    let cases: [(&str, &[Argument<'_>]); 5] = [
        ("MAKE-TWO-WAY-STREAM", &[output, output]),
        ("MAKE-BROADCAST-STREAM", &[input]),
        ("FILE-LENGTH", &[input]),
        ("MAKE-STRING-INPUT-STREAM", &[Text("abc"), Fixnum(4)]),
        ("ECHO-STREAM-INPUT-STREAM", &[input]),
    ];
    for (name, arguments) in cases {
        let result = sweep(name, arguments)?;
        assert_eq!(result, Err(ObjectError::TypeError), "{name}");
    }
    Ok(())
}

#[test]
fn writing_a_string_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let output = Call("MAKE-STRING-OUTPUT-STREAM", &[]);
    assert_eq!(sweep("WRITE-STRING", &[Text("abc"), output])?, Ok(()));
    Ok(())
}
