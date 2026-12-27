//! Regression tests for PARSE-NAMESTRING.
use ncl_object::{
    FunctionObject, Local, MultipleValues, ObjectError, Runtime, Scope, ThreadContext, Word,
    string_length, string_ref,
};

fn checked<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("unexpected error: {error:?}"))
}

fn runtime_and_context() -> (Runtime, ThreadContext) {
    let runtime = checked(Runtime::new());
    let mut ctx = ThreadContext::new();
    checked(ctx.register(&runtime));
    checked(ncl_clos::register(&runtime, &mut ctx));
    checked(ncl_conditions::register(&runtime, &mut ctx));
    checked(ncl_lib_pathnames::register(&mut ctx, &runtime));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Vec<Word>, ObjectError> {
    let (package, name) = name.split_once("::").unwrap_or(("COMMON-LISP", name));
    let function = runtime
        .function(ctx, package, name)
        .unwrap_or_else(|| panic!("missing function: {name}"));
    let function = checked(FunctionObject::try_from(function));
    let mut values = MultipleValues::new();
    let primary = runtime
        .call_builtin_if_registered(ctx, function, args, &mut values)
        .unwrap_or_else(|| panic!("not a builtin: {name}"))?;
    Ok(if values.is_explicit() {
        values.as_slice().to_vec()
    } else {
        vec![primary]
    })
}

fn text(ctx: &ThreadContext, word: Word) -> String {
    (0..checked(string_length(ctx, word)))
        .map(|i| checked(string_ref(ctx, word, i)))
        .collect()
}

#[test]
fn parses_strings_and_pathnames() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    for (input, position) in [("", 0), ("file.lisp", 9)] {
        let input_word = checked(scope.make_string(&runtime, &input.chars().collect::<Vec<_>>()));
        let arg = scope.get(input_word).as_word();
        let parsed = checked(call(
            &runtime,
            scope.context_mut(),
            "PARSE-NAMESTRING",
            &[arg],
        ));
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1], Word::fixnum(position));
        let pathname = scope.root::<Word>(Local::from_word(parsed[0]));
        let arg = scope.get(pathname).as_word();
        let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
        assert_eq!(text(scope.context(), namestring[0]), input);
        let arg = scope.get(pathname).as_word();
        let again = checked(call(
            &runtime,
            scope.context_mut(),
            "PARSE-NAMESTRING",
            &[arg],
        ));
        assert_eq!(again, vec![scope.get(pathname).as_word(), Word::fixnum(0)]);
    }
}

#[test]
fn bounds_and_invalid_types() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &"xxfile.lispzz".chars().collect::<Vec<_>>()));
    let default = checked(scope.make_string(&runtime, &[]));
    let start = checked(scope.intern(&runtime, "KEYWORD", "START"));
    let end = checked(scope.intern(&runtime, "KEYWORD", "END"));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(start).as_word(),
        Word::fixnum(2),
        scope.get(end).as_word(),
        Word::fixnum(11),
    ];
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(result[1], Word::fixnum(11));
    let pathname = scope.root::<Word>(Local::from_word(result[0]));
    let arg = scope.get(pathname).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "file.lisp");
    assert!(
        call(
            &runtime,
            scope.context_mut(),
            "PARSE-NAMESTRING",
            &[Word::fixnum(42)]
        )
        .is_err()
    );
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(start).as_word(),
        Word::fixnum(-1),
    ];
    assert!(call(&runtime, scope.context_mut(), "PARSE-NAMESTRING", &args).is_err());
}

#[test]
fn logical_host_and_junk() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let host = checked(scope.make_string(&runtime, &"SYSX".chars().collect::<Vec<_>>()));
    let arg = scope.get(host).as_word();
    checked(call(
        &runtime,
        scope.context_mut(),
        "NCL-EXT::LOGICAL-PATHNAME-TRANSLATIONS-SET",
        &[arg, Word::NIL],
    ));
    let default = checked(scope.make_string(&runtime, &[]));
    let input = checked(scope.make_string(&runtime, &"foo.lisp".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(input).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(parsed[1], Word::fixnum(8));
    let pathname = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(pathname).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "SYSX:FOO.LISP");
    let invalid = checked(scope.make_string(&runtime, &"A/B".chars().collect::<Vec<_>>()));
    let junk = checked(scope.intern(&runtime, "KEYWORD", "JUNK-ALLOWED"));
    let args = [
        scope.get(invalid).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
        scope.get(junk).as_word(),
        Word::TRUE,
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(parsed, vec![Word::NIL, Word::fixnum(1)]);
}

#[test]
fn defaults_and_gc_stress() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let host = checked(scope.make_string(&runtime, &"SYSX".chars().collect::<Vec<_>>()));
    let arg = scope.get(host).as_word();
    checked(call(
        &runtime,
        scope.context_mut(),
        "NCL-EXT::LOGICAL-PATHNAME-TRANSLATIONS-SET",
        &[arg, Word::NIL],
    ));
    let default =
        checked(scope.make_string(&runtime, &"SYSX:DIR;BASE.LISP".chars().collect::<Vec<_>>()));
    let input = checked(scope.make_string(&runtime, &"foo.lisp".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
    ];
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    let pathname = scope.root::<Word>(Local::from_word(result[0]));
    assert_eq!(result[1], Word::fixnum(8));
    let arg = scope.get(pathname).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "SYSX:FOO.LISP");
    let args = [
        scope.get(input).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
    ];
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(result[1], Word::fixnum(8));
}

fn rejects(runtime: &Runtime, scope: &mut Scope<'_>, args: &[Word]) {
    assert!(call(runtime, scope.context_mut(), "PARSE-NAMESTRING", args).is_err());
    let _ = scope.context_mut().take_pending_runtime_errors();
    let _ = scope.context_mut().take_pending_condition();
}

#[test]
fn argument_validation_and_keyword_rules() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &"abcdef".chars().collect::<Vec<_>>()));
    let default = checked(scope.make_string(&runtime, &[]));
    let start = checked(scope.intern(&runtime, "KEYWORD", "START"));
    let end = checked(scope.intern(&runtime, "KEYWORD", "END"));
    let junk = checked(scope.intern(&runtime, "KEYWORD", "JUNK-ALLOWED"));
    let extra = checked(scope.intern(&runtime, "KEYWORD", "EXTRA"));
    let allow = checked(scope.intern(&runtime, "KEYWORD", "ALLOW-OTHER-KEYS"));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(start).as_word(),
    ];
    rejects(&runtime, &mut scope, &args);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(extra).as_word(),
        Word::TRUE,
    ];
    rejects(&runtime, &mut scope, &args);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(start).as_word(),
        Word::fixnum(5),
        scope.get(end).as_word(),
        Word::fixnum(2),
    ];
    rejects(&runtime, &mut scope, &args);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(end).as_word(),
        Word::fixnum(99),
    ];
    rejects(&runtime, &mut scope, &args);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(end).as_word(),
        Word::TRUE,
    ];
    rejects(&runtime, &mut scope, &args);
    let args = [scope.get(input).as_word(), Word::fixnum(1)];
    rejects(&runtime, &mut scope, &args);
    let args = [scope.get(input).as_word(), Word::NIL, Word::fixnum(1)];
    rejects(&runtime, &mut scope, &args);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(extra).as_word(),
        Word::TRUE,
        scope.get(allow).as_word(),
        Word::TRUE,
        scope.get(start).as_word(),
        Word::fixnum(1),
        scope.get(start).as_word(),
        Word::fixnum(3),
        scope.get(end).as_word(),
        Word::NIL,
        scope.get(junk).as_word(),
        Word::TRUE,
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(parsed[1], Word::fixnum(6));
    let path = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(path).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "bcdef");
}

#[test]
fn logical_default_explicit_host_and_errors() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let host = checked(scope.make_string(&runtime, &"SYSX".chars().collect::<Vec<_>>()));
    let arg = scope.get(host).as_word();
    checked(call(
        &runtime,
        scope.context_mut(),
        "NCL-EXT::LOGICAL-PATHNAME-TRANSLATIONS-SET",
        &[arg, Word::NIL],
    ));
    let explicit =
        checked(scope.make_string(&runtime, &"SYSX:DIR;BASE.LISP".chars().collect::<Vec<_>>()));
    let arg = scope.get(explicit).as_word();
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &[arg],
    ));
    let default = scope.root::<Word>(Local::from_word(parsed[0]));
    let input = checked(scope.make_string(&runtime, &"new.lisp".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    let path = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(path).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "SYSX:NEW.LISP");
    let args = [scope.get(default).as_word(), scope.get(host).as_word()];
    let same = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(same, vec![scope.get(default).as_word(), Word::fixnum(0)]);
    let empty = checked(scope.make_string(&runtime, &[]));
    let args = [
        scope.get(empty).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(parsed[1], Word::fixnum(0));
    let path = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(path).as_word();
    let version = checked(call(
        &runtime,
        scope.context_mut(),
        "PATHNAME-VERSION",
        &[arg],
    ));
    assert_eq!(version[0], Word::NIL);
    let mismatch = checked(scope.make_string(&runtime, &"OTHER:FILE".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(mismatch).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
    ];
    rejects(&runtime, &mut scope, &args);
    let invalid = checked(scope.make_string(&runtime, &"A/B".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(invalid).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
    ];
    rejects(&runtime, &mut scope, &args);
    let unknown = checked(scope.make_string(&runtime, &"UNKNOWN".chars().collect::<Vec<_>>()));
    let args = [scope.get(input).as_word(), scope.get(unknown).as_word()];
    rejects(&runtime, &mut scope, &args);
}

#[path = "parse_namestring/extra.rs"]
mod extra;
