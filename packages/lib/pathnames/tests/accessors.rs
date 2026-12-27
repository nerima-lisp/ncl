//! Component accessors and component namestrings.
use ncl_object::{
    FunctionObject, Local, MultipleValues, ObjectError, Runtime, Scope, ThreadContext, Word, car,
    cdr, string_length, string_ref, symbol_name,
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

fn text(ctx: &ThreadContext, word: Word) -> String {
    (0..checked(string_length(ctx, word)))
        .map(|i| checked(string_ref(ctx, word, i)))
        .collect()
}

fn lookup(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("missing function: {name}"));
    checked(FunctionObject::try_from(function))
}

fn apply(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    function: FunctionObject,
    args: &[Word],
) -> Word {
    let mut values = MultipleValues::new();
    checked(
        runtime
            .call_builtin_if_registered(ctx, function, args, &mut values)
            .unwrap_or_else(|| panic!("not a builtin")),
    )
}

fn invoke(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    let mut scope = Scope::new(ctx);
    let handles = args
        .iter()
        .map(|word| scope.root::<Word>(Local::from_word(*word)))
        .collect::<Vec<_>>();
    let function = lookup(runtime, scope.context_mut(), name);
    let args = handles
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    apply(runtime, scope.context_mut(), function, &args)
}

/// Call `name` on a string designator plus keyword/value pairs and print the result.
fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    path: &str,
    options: &[(&str, &str)],
) -> Result<String, ObjectError> {
    let mut scope = Scope::new(ctx);
    let path = checked(scope.make_string(runtime, &path.chars().collect::<Vec<_>>()));
    let mut handles = vec![path];
    for (key, value) in options {
        handles.push(checked(scope.intern(runtime, "KEYWORD", key)));
        handles.push(checked(scope.intern(runtime, "KEYWORD", value)));
    }
    let function = runtime
        .function(scope.context_mut(), "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("missing function: {name}"));
    let function = checked(FunctionObject::try_from(function));
    // Read the arguments after the lookup: it allocates, and stress mode moves them.
    let args = handles
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let mut values = MultipleValues::new();
    let result = runtime
        .call_builtin_if_registered(scope.context_mut(), function, &args, &mut values)
        .unwrap_or_else(|| panic!("not a builtin: {name}"))?;
    Ok(show(scope.context_mut(), result))
}

fn show(ctx: &mut ThreadContext, word: Word) -> String {
    if word == Word::NIL {
        return "NIL".to_owned();
    }
    if word.is_cons() {
        let mut items = Vec::new();
        let mut cursor = word;
        while cursor != Word::NIL {
            let item = checked(car(ctx, cursor));
            items.push(show(ctx, item));
            cursor = checked(cdr(ctx, cursor));
        }
        return format!("({})", items.join(" "));
    }
    if string_length(ctx, word).is_ok() {
        return format!("\"{}\"", text(ctx, word));
    }
    let name = checked(symbol_name(ctx, word));
    format!(":{}", text(ctx, name))
}

#[test]
fn physical_namestring_components() {
    let (runtime, mut ctx) = runtime_and_context();
    for (name, path, expected) in [
        ("PATHNAME-HOST", "/a/b.c", "NIL"),
        ("PATHNAME-DEVICE", "/a/b.c", "NIL"),
        ("PATHNAME-NAME", "/a/b.c", "\"b\""),
        ("PATHNAME-TYPE", "/a/b.c", "\"c\""),
        ("PATHNAME-NAME", "/a/", "NIL"),
        ("PATHNAME-TYPE", "/a/b", "NIL"),
        ("PATHNAME-NAME", "/a/*.c", ":WILD"),
        ("PATHNAME-DIRECTORY", "/a/b.c", "(:ABSOLUTE \"a\")"),
        ("PATHNAME-DIRECTORY", "a/b.c", "(:RELATIVE \"a\")"),
        ("PATHNAME-DIRECTORY", "b.c", "NIL"),
        ("HOST-NAMESTRING", "/a/b.c", "NIL"),
        ("DIRECTORY-NAMESTRING", "/a/b.c", "\"/a/\""),
        ("DIRECTORY-NAMESTRING", "b.c", "\"\""),
        ("FILE-NAMESTRING", "/a/b.c", "\"b.c\""),
        ("FILE-NAMESTRING", "/a/", "\"\""),
    ] {
        let actual = checked(call(&runtime, &mut ctx, name, path, &[]));
        assert_eq!(actual, expected, "{name} {path}");
    }
}

#[test]
fn common_case_inverts_single_case_components() {
    let (runtime, mut ctx) = runtime_and_context();
    for (name, expected) in [
        ("PATHNAME-NAME", "\"B\""),
        ("PATHNAME-TYPE", "\"c\""),
        ("PATHNAME-DIRECTORY", "(:ABSOLUTE \"Mixed\")"),
    ] {
        let actual = checked(call(
            &runtime,
            &mut ctx,
            name,
            "/Mixed/b.C",
            &[("CASE", "COMMON")],
        ));
        assert_eq!(actual, expected, "{name}");
    }
    let local = checked(call(
        &runtime,
        &mut ctx,
        "PATHNAME-NAME",
        "b",
        &[("CASE", "LOCAL")],
    ));
    assert_eq!(local, "\"b\"");
}

#[test]
fn keyword_arguments_are_checked() {
    let (runtime, mut ctx) = runtime_and_context();
    for options in [&[("FOO", "LOCAL")][..], &[("CASE", "OTHER")]] {
        let result = call(&runtime, &mut ctx, "PATHNAME-NAME", "b", options);
        assert_eq!(result, Err(ObjectError::TypeError), "{options:?}");
    }
    let allowed = checked(call(
        &runtime,
        &mut ctx,
        "PATHNAME-NAME",
        "b",
        &[("ALLOW-OTHER-KEYS", "T"), ("FOO", "LOCAL")],
    ));
    assert_eq!(allowed, "\"b\"");
}

/// Designator checks allocate, so instance arguments must survive a moving collection.
#[test]
fn pathname_instances_survive_collection_in_designator_checks() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let path = checked(scope.make_string(&runtime, &['a', '.', 'b']));
    let namestring = scope.get(path).as_word();
    let pathname = invoke(&runtime, scope.context_mut(), "PATHNAME", &[namestring]);
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    for (name, expected) in [
        ("PATHNAMEP", None),
        ("PATHNAME", None),
        ("NAMESTRING", Some("a.b")),
        ("PARSE-NAMESTRING", None),
        ("MERGE-PATHNAMES", None),
    ] {
        let function = lookup(&runtime, scope.context_mut(), name);
        let arg = scope.get(pathname).as_word();
        let result = apply(&runtime, scope.context_mut(), function, &[arg]);
        if let Some(expected) = expected {
            assert_eq!(text(scope.context(), result), expected, "{name}");
        } else {
            assert_ne!(result, Word::NIL, "{name}");
        }
    }
}

fn extension(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    let function = runtime
        .function(ctx, "NCL-EXT", name)
        .unwrap_or_else(|| panic!("missing function: {name}"));
    checked(FunctionObject::try_from(function))
}

#[test]
fn logical_namestring_components() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let host = checked(scope.make_string(&runtime, &['H']));
    let set = extension(
        &runtime,
        scope.context_mut(),
        "LOGICAL-PATHNAME-TRANSLATIONS-SET",
    );
    let host = scope.get(host).as_word();
    apply(&runtime, scope.context_mut(), set, &[host, Word::NIL]);

    for (namestring, name, expected) in [
        ("H:A;B;C.D", "PATHNAME-HOST", "\"H\""),
        ("H:A;B;C.D", "PATHNAME-DEVICE", ":UNSPECIFIC"),
        ("H:A;B;C.D", "PATHNAME-DIRECTORY", "(:ABSOLUTE \"A\" \"B\")"),
        ("H:A;B;C.D", "PATHNAME-NAME", "\"C\""),
        ("H:A;B;C.D", "PATHNAME-TYPE", "\"D\""),
        ("H:A;B;C.D", "HOST-NAMESTRING", "\"H\""),
        ("H:A;B;C.D", "DIRECTORY-NAMESTRING", "\"A;B;\""),
        ("H:A;B;C.D", "FILE-NAMESTRING", "\"C.D\""),
        ("H:;A;C", "PATHNAME-DIRECTORY", "(:RELATIVE \"A\")"),
        ("H:C", "PATHNAME-DIRECTORY", "(:ABSOLUTE)"),
        ("H:C", "PATHNAME-TYPE", "NIL"),
        ("H:A;", "PATHNAME-NAME", "NIL"),
        ("H:;C", "PATHNAME-DIRECTORY", "(:RELATIVE)"),
    ] {
        let string = checked(scope.make_string(&runtime, &namestring.chars().collect::<Vec<_>>()));
        let string = scope.get(string).as_word();
        let pathname = invoke(&runtime, scope.context_mut(), "LOGICAL-PATHNAME", &[string]);
        let pathname = scope.root::<Word>(Local::from_word(pathname));
        let function = lookup(&runtime, scope.context_mut(), name);
        let arg = scope.get(pathname).as_word();
        let result = apply(&runtime, scope.context_mut(), function, &[arg]);
        let actual = show(scope.context_mut(), result);
        assert_eq!(actual, expected, "{name} {namestring}");
    }
}

#[test]
fn logical_translations_reject_a_non_string_host() {
    let (runtime, mut ctx) = runtime_and_context();
    let function = lookup(&runtime, &mut ctx, "LOGICAL-PATHNAME-TRANSLATIONS");
    let mut values = MultipleValues::new();
    let result =
        runtime.call_builtin_if_registered(&mut ctx, function, &[Word::fixnum(1)], &mut values);
    assert_eq!(result, Some(Err(ObjectError::TypeError)));
}

/// Logical words are already in the customary case, which `:COMMON` asks to keep.
#[test]
fn common_case_keeps_logical_components() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let host = checked(scope.make_string(&runtime, &['H']));
    let set = extension(
        &runtime,
        scope.context_mut(),
        "LOGICAL-PATHNAME-TRANSLATIONS-SET",
    );
    let host = scope.get(host).as_word();
    apply(&runtime, scope.context_mut(), set, &[host, Word::NIL]);
    let string = checked(scope.make_string(&runtime, &"H:A;C.D".chars().collect::<Vec<_>>()));
    let string = scope.get(string).as_word();
    let pathname = invoke(&runtime, scope.context_mut(), "LOGICAL-PATHNAME", &[string]);
    let pathname = scope.root::<Word>(Local::from_word(pathname));
    let case = checked(scope.intern(&runtime, "KEYWORD", "CASE"));
    let common = checked(scope.intern(&runtime, "KEYWORD", "COMMON"));

    for (name, expected) in [
        ("PATHNAME-NAME", "\"C\""),
        ("PATHNAME-TYPE", "\"D\""),
        ("PATHNAME-DIRECTORY", "(:ABSOLUTE \"A\")"),
        ("PATHNAME-HOST", "\"H\""),
    ] {
        let function = lookup(&runtime, scope.context_mut(), name);
        let args = [pathname, case, common].map(|handle| scope.get(handle).as_word());
        let result = apply(&runtime, scope.context_mut(), function, &args);
        let actual = show(scope.context_mut(), result);
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn user_homedir_pathname_names_the_home_directory() {
    let (runtime, mut ctx) = runtime_and_context();
    let pathname = invoke(&runtime, &mut ctx, "USER-HOMEDIR-PATHNAME", &[]);
    let namestring = invoke(&runtime, &mut ctx, "DIRECTORY-NAMESTRING", &[pathname]);
    let home = std::env::home_dir().unwrap_or_else(|| panic!("no home directory"));
    assert_eq!(
        text(&ctx, namestring).trim_end_matches(std::path::MAIN_SEPARATOR),
        home.to_string_lossy()
    );
}

#[test]
fn make_pathname_accepts_only_an_absent_host_and_device() {
    let (runtime, mut ctx) = runtime_and_context();
    for key in ["HOST", "DEVICE"] {
        for (value, accepted) in [("UNSPECIFIC", true), ("NEWEST", false)] {
            let mut scope = Scope::new(&mut ctx);
            let handles = [key, value].map(|name| checked(scope.intern(&runtime, "KEYWORD", name)));
            let function = lookup(&runtime, scope.context_mut(), "MAKE-PATHNAME");
            let args = handles.map(|handle| scope.get(handle).as_word());
            let mut values = MultipleValues::new();
            let result = runtime
                .call_builtin_if_registered(scope.context_mut(), function, &args, &mut values)
                .unwrap_or_else(|| panic!("not a builtin"));
            assert_eq!(result.is_ok(), accepted, "{key} {value}");
        }
    }
}

/// One argument of a `MAKE-PATHNAME` call that is expected to be rejected.
#[derive(Clone, Copy, Debug)]
enum Argument {
    Keyword(&'static str),
    Text(&'static str),
    Number,
    Directory(&'static [Self]),
}

fn argument<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    argument: Argument,
) -> ncl_object::Handle<'scope> {
    match argument {
        Argument::Keyword(name) => checked(scope.intern(runtime, "KEYWORD", name)),
        Argument::Text(text) => {
            checked(scope.make_string(runtime, &text.chars().collect::<Vec<_>>()))
        }
        Argument::Number => scope.root(Local::from_word(Word::fixnum(1))),
        Argument::Directory(items) => {
            let mut handles = scope.root_many(&[]);
            for item in items {
                let item = self::argument(scope, runtime, *item);
                let word = Local::from_word(scope.get(item).as_word());
                handles.push(scope, word);
            }
            checked(scope.make_list(runtime, &handles))
        }
    }
}

#[test]
fn make_pathname_rejects_malformed_arguments() {
    use Argument::{Directory, Keyword, Number, Text};
    let cases: &[&[Argument]] = &[
        &[Keyword("NAME")],
        &[Text("name"), Text("a")],
        &[Keyword("BOGUS"), Text("a")],
        &[Keyword("CASE"), Keyword("BOGUS")],
        &[Keyword("CASE"), Number],
        &[Keyword("NAME"), Number],
        &[Keyword("NAME"), Keyword("BOGUS")],
        &[Keyword("TYPE"), Number],
        &[Keyword("DIRECTORY"), Directory(&[Keyword("BOGUS")])],
        &[Keyword("DIRECTORY"), Directory(&[Number])],
        &[
            Keyword("DIRECTORY"),
            Directory(&[Keyword("ABSOLUTE"), Keyword("BOGUS")]),
        ],
        &[
            Keyword("DIRECTORY"),
            Directory(&[Keyword("ABSOLUTE"), Number]),
        ],
        &[Keyword("VERSION"), Text("a")],
        &[Keyword("DEFAULTS"), Number],
        &[Keyword("HOST"), Text("a")],
    ];
    let (runtime, mut ctx) = runtime_and_context();
    for case in cases {
        let mut scope = Scope::new(&mut ctx);
        let handles = case
            .iter()
            .map(|item| argument(&mut scope, &runtime, *item))
            .collect::<Vec<_>>();
        let function = lookup(&runtime, scope.context_mut(), "MAKE-PATHNAME");
        let args = handles
            .iter()
            .map(|handle| scope.get(*handle))
            .map(Local::as_word)
            .collect::<Vec<_>>();
        let mut values = MultipleValues::new();
        let result = runtime
            .call_builtin_if_registered(scope.context_mut(), function, &args, &mut values)
            .unwrap_or_else(|| panic!("not a builtin"));
        assert!(result.is_err(), "{case:?}");
    }
}

#[test]
fn registration_reports_an_unregistered_context() {
    let runtime = checked(Runtime::new());
    let mut ctx = ThreadContext::new();
    assert!(ncl_lib_pathnames::register(&mut ctx, &runtime).is_err());
}

#[test]
fn merge_pathnames_rejects_bad_arguments() {
    use Argument::{Keyword, Number, Text};
    let cases: &[&[Argument]] = &[
        &[Text("a"), Text("b"), Keyword("NEWEST"), Text("c")],
        &[Number],
        &[Text("a"), Number],
        &[Text("a"), Text("b"), Keyword("BOGUS")],
        &[Text("a"), Text("b"), Text("c")],
    ];
    let (runtime, mut ctx) = runtime_and_context();
    for case in cases {
        let mut scope = Scope::new(&mut ctx);
        let handles = case
            .iter()
            .map(|item| argument(&mut scope, &runtime, *item))
            .collect::<Vec<_>>();
        let function = lookup(&runtime, scope.context_mut(), "MERGE-PATHNAMES");
        let args = handles
            .iter()
            .map(|handle| scope.get(*handle))
            .map(Local::as_word)
            .collect::<Vec<_>>();
        let mut values = MultipleValues::new();
        let result = runtime
            .call_builtin_if_registered(scope.context_mut(), function, &args, &mut values)
            .unwrap_or_else(|| panic!("not a builtin"));
        assert!(result.is_err(), "{case:?}");
    }
}
