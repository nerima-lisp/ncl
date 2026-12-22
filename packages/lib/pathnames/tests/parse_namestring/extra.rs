use super::{call, checked, rejects, runtime_and_context, text};
use ncl_object::{Local, Scope, Word};

#[test]
fn logical_versions_and_host_selection() {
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
    for (input, expected) in [
        ("SYSX:FOO.LISP.12", "SYSX:FOO.LISP.12"),
        ("SYSX:FOO.LISP.*", "SYSX:FOO.LISP.*"),
        ("SYSX:DIR;FILE.LISP.NEWEST", "SYSX:DIR;FILE.LISP.NEWEST"),
        (
            "SYSX:DIR;FILE.LISP.123456789012345678901",
            "SYSX:DIR;FILE.LISP.123456789012345678901",
        ),
    ] {
        let input = checked(scope.make_string(&runtime, &input.chars().collect::<Vec<_>>()));
        let arg = scope.get(input).as_word();
        let parsed = checked(call(
            &runtime,
            scope.context_mut(),
            "PARSE-NAMESTRING",
            &[arg],
        ));
        let pathname = scope.root::<Word>(Local::from_word(parsed[0]));
        let arg = scope.get(pathname).as_word();
        let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
        assert_eq!(text(scope.context(), namestring[0]), expected);
    }
    let input = checked(scope.make_string(&runtime, &"file".chars().collect::<Vec<_>>()));
    let unknown_default =
        checked(scope.make_string(&runtime, &"MISSING:FILE.LISP".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(unknown_default).as_word(),
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    let pathname = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(pathname).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "file");
    let args = [scope.get(pathname).as_word(), scope.get(host).as_word()];
    rejects(&runtime, &mut scope, &args);
}

#[test]
fn duplicate_options_and_explicit_junk() {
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
    let input = checked(scope.make_string(&runtime, &"SYSX:A/B".chars().collect::<Vec<_>>()));
    let junk = checked(scope.intern(&runtime, "KEYWORD", "JUNK-ALLOWED"));
    let end = checked(scope.intern(&runtime, "KEYWORD", "END"));
    let allow = checked(scope.intern(&runtime, "KEYWORD", "ALLOW-OTHER-KEYS"));
    let args = [
        scope.get(input).as_word(),
        scope.get(host).as_word(),
        scope.get(default).as_word(),
        scope.get(junk).as_word(),
        Word::TRUE,
        scope.get(junk).as_word(),
        Word::NIL,
        scope.get(end).as_word(),
        Word::NIL,
        scope.get(end).as_word(),
        Word::fixnum(0),
        scope.get(allow).as_word(),
        Word::NIL,
        scope.get(allow).as_word(),
        Word::TRUE,
    ];
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(parsed, vec![Word::NIL, Word::fixnum(6)]);
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        Word::fixnum(10),
        Word::NIL,
    ];
    rejects(&runtime, &mut scope, &args);
}

#[test]
fn parsed_logical_pathnames_interoperate_with_logical_pathname() {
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
    let input =
        checked(scope.make_string(&runtime, &"SYSX:FOO.LISP.12".chars().collect::<Vec<_>>()));
    let arg = scope.get(input).as_word();
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &[arg],
    ));
    let path = scope.root::<Word>(Local::from_word(parsed[0]));
    let arg = scope.get(path).as_word();
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "LOGICAL-PATHNAME",
        &[arg],
    ));
    assert_eq!(result, vec![scope.get(path).as_word()]);
    let arg = scope.get(path).as_word();
    let version = checked(call(
        &runtime,
        scope.context_mut(),
        "PATHNAME-VERSION",
        &[arg],
    ));
    assert_eq!(version, vec![Word::fixnum(12)]);
    for input in ["SYSX:A/B", "MISSING:FOO.LISP"] {
        let input = checked(scope.make_string(&runtime, &input.chars().collect::<Vec<_>>()));
        let arg = scope.get(input).as_word();
        assert!(call(&runtime, scope.context_mut(), "LOGICAL-PATHNAME", &[arg]).is_err());
        let _ = scope.context_mut().take_pending_runtime_errors();
        let _ = scope.context_mut().take_pending_condition();
    }
    assert!(
        call(
            &runtime,
            scope.context_mut(),
            "LOGICAL-PATHNAME",
            &[Word::fixnum(42)]
        )
        .is_err()
    );
}

#[test]
fn parsed_physical_pathname_works_with_versioned_merging() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &"file".chars().collect::<Vec<_>>()));
    let defaults =
        checked(scope.make_string(&runtime, &"/tmp/base.lisp".chars().collect::<Vec<_>>()));
    let arg = scope.get(input).as_word();
    let parsed = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &[arg],
    ));
    let path = scope.root::<Word>(Local::from_word(parsed[0]));
    let args = [
        scope.get(path).as_word(),
        scope.get(defaults).as_word(),
        Word::fixnum(7),
    ];
    let merged = checked(call(
        &runtime,
        scope.context_mut(),
        "MERGE-PATHNAMES",
        &args,
    ));
    let merged = scope.root::<Word>(Local::from_word(merged[0]));
    let arg = scope.get(merged).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "/tmp/file.lisp");
    let arg = scope.get(merged).as_word();
    let version = checked(call(
        &runtime,
        scope.context_mut(),
        "PATHNAME-VERSION",
        &[arg],
    ));
    assert_eq!(version, vec![Word::fixnum(7)]);
    let args = [
        scope.get(path).as_word(),
        scope.get(defaults).as_word(),
        Word::fixnum(-1),
    ];
    assert!(call(&runtime, scope.context_mut(), "MERGE-PATHNAMES", &args).is_err());
}

#[test]
fn accepts_logical_pathname_subclass_and_rejects_unrelated_instances() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let other = checked(ncl_clos::make_class(
        scope.context_mut(),
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::fixnum(0),
    ));
    let other = scope.root::<Word>(Local::from_word(other));
    let logical = checked(
        runtime
            .class(scope.context_mut(), "LOGICAL-PATHNAME")
            .ok_or("missing logical pathname class"),
    );
    let logical = scope.root::<Word>(Local::from_word(logical));
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let tail = checked(scope.make_cons(&runtime, logical, nil));
    let parents = checked(scope.make_cons(&runtime, other, tail));
    let parents_word = scope.get(parents).as_word();
    let subclass = checked(ncl_clos::make_class(
        scope.context_mut(),
        &runtime,
        Word::NIL,
        parents_word,
        Word::NIL,
        Word::fixnum(0),
    ));
    let subclass = scope.root::<Word>(Local::from_word(subclass));
    let namestring =
        checked(scope.make_string(&runtime, &"SYSX:FILE.LISP".chars().collect::<Vec<_>>()));
    let class_word = scope.get(subclass).as_word();
    let name_word = scope.get(namestring).as_word();
    let instance = checked(ncl_clos::make_instance(
        scope.context_mut(),
        &runtime,
        class_word,
        &[name_word, Word::NIL],
    ));
    let instance = scope.root::<Word>(Local::from_word(instance));
    let arg = scope.get(instance).as_word();
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &[arg],
    ));
    assert_eq!(result, vec![scope.get(instance).as_word(), Word::fixnum(0)]);
    let class_word = scope.get(other).as_word();
    let unrelated = checked(ncl_clos::make_instance(
        scope.context_mut(),
        &runtime,
        class_word,
        &[],
    ));
    let unrelated = scope.root::<Word>(Local::from_word(unrelated));
    let args = [scope.get(unrelated).as_word()];
    rejects(&runtime, &mut scope, &args);
    let input = checked(scope.make_string(&runtime, &"foo".chars().collect::<Vec<_>>()));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(unrelated).as_word(),
    ];
    rejects(&runtime, &mut scope, &args);
}

#[test]
fn odd_keyword_arguments_signal_program_error() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &[]));
    let start = checked(scope.intern(&runtime, "KEYWORD", "START"));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(input).as_word(),
        scope.get(start).as_word(),
    ];
    assert!(call(&runtime, scope.context_mut(), "PARSE-NAMESTRING", &args).is_err());
    assert_program_error(&runtime, &mut scope);
}

#[test]
fn unknown_keyword_signals_program_error() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &[]));
    let foo = checked(scope.intern(&runtime, "KEYWORD", "FOO"));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(input).as_word(),
        scope.get(foo).as_word(),
        Word::NIL,
    ];
    assert!(call(&runtime, scope.context_mut(), "PARSE-NAMESTRING", &args).is_err());
    assert_program_error(&runtime, &mut scope);
}

#[test]
fn start_without_end_returns_original_string_position() {
    let (runtime, mut ctx) = runtime_and_context();
    let mut scope = Scope::new(&mut ctx);
    let input = checked(scope.make_string(&runtime, &"abcdef".chars().collect::<Vec<_>>()));
    let default = checked(scope.make_string(&runtime, &[]));
    let start = checked(scope.intern(&runtime, "KEYWORD", "START"));
    let args = [
        scope.get(input).as_word(),
        Word::NIL,
        scope.get(default).as_word(),
        scope.get(start).as_word(),
        Word::fixnum(2),
    ];
    let result = checked(call(
        &runtime,
        scope.context_mut(),
        "PARSE-NAMESTRING",
        &args,
    ));
    assert_eq!(result[1], Word::fixnum(6));
    let path = scope.root::<Word>(Local::from_word(result[0]));
    let arg = scope.get(path).as_word();
    let namestring = checked(call(&runtime, scope.context_mut(), "NAMESTRING", &[arg]));
    assert_eq!(text(scope.context(), namestring[0]), "cdef");
}

fn assert_program_error(runtime: &ncl_object::Runtime, scope: &mut Scope<'_>) {
    let condition = checked(
        scope
            .context_mut()
            .take_pending_condition()
            .ok_or("missing condition"),
    );
    let condition = scope.root::<Word>(Local::from_word(condition));
    let expected = checked(
        ncl_conditions::ConditionIdentifier::ProgramError
            .class(scope.context_mut(), runtime)
            .ok_or("missing PROGRAM-ERROR class"),
    );
    let expected = scope.root::<Word>(Local::from_word(expected.as_word()));
    let actual = checked(ncl_conditions::condition_class_of(
        scope.context(),
        scope.get(condition).as_word(),
    ));
    assert_eq!(actual.as_word(), scope.get(expected).as_word());
}
