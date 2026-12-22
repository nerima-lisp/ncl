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
