//! Designators, options, files, and translation lists the pathname builtins must refuse.

use std::error::Error;
use std::path::{Path, PathBuf};

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, make_cons,
    make_string, set_symbol_value, string_length, string_ref,
};

/// An object to build and pass to a builtin.
#[derive(Clone, Copy, Debug)]
enum Object<'a> {
    Nil,
    Fixnum(i64),
    Text(&'a str),
    Keyword(&'a str),
    Symbol(&'a str),
    Condition(&'a str),
    List(&'a [Self]),
    Dotted(&'a [Self], &'a Self),
}

use Object::{Condition, Dotted, Fixnum, Keyword, List, Nil, Symbol, Text};

struct Lisp {
    runtime: Runtime,
    ctx: ThreadContext,
}

impl Lisp {
    fn new() -> Result<Self, ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime)?;
        ncl_conditions::register(&runtime)?;
        ncl_lib_pathnames::register(&mut ctx, &runtime)?;
        Ok(Self { runtime, ctx })
    }

    fn symbol(&mut self, package: &str, name: &str) -> Result<Word, ObjectError> {
        let package = self.runtime.ensure_package(&mut self.ctx, package)?;
        Ok(Package::from_word(package)
            .intern(&mut self.ctx, &self.runtime, name)?
            .0)
    }

    fn build(&mut self, object: &Object<'_>) -> Result<HeapRootedWord, ObjectError> {
        let word = match object {
            Nil => Word::NIL,
            Fixnum(value) => Word::fixnum(*value),
            Text(value) => {
                let value = value.chars().collect::<Vec<_>>();
                make_string(&mut self.ctx, &self.runtime, &value)?
            }
            Keyword(name) => self.symbol("KEYWORD", name)?,
            Symbol(name) => self.symbol("COMMON-LISP", name)?,
            Condition(name) => {
                let class = ncl_conditions::condition_class(&mut self.ctx, &self.runtime, name)
                    .ok_or(ObjectError::Layout)?;
                ncl_conditions::make_condition(&mut self.ctx, &self.runtime, class, &[])
                    .map_err(|_| ObjectError::Layout)?
            }
            List(items) => return self.build_list(items, &Nil),
            Dotted(items, tail) => return self.build_list(items, tail),
        };
        HeapRootedWord::new(&self.ctx, word)
    }

    fn build_list(
        &mut self,
        items: &[Object<'_>],
        tail: &Object<'_>,
    ) -> Result<HeapRootedWord, ObjectError> {
        let mut list = self.build(tail)?;
        for item in items.iter().rev() {
            let item = self.build(item)?;
            let cell = make_cons(&mut self.ctx, &self.runtime, item.get(), list.get())?;
            list = HeapRootedWord::new(&self.ctx, cell)?;
        }
        Ok(list)
    }

    fn call_in(
        &mut self,
        package: &str,
        name: &str,
        arguments: &[Object<'_>],
    ) -> Result<Word, ObjectError> {
        let arguments = arguments
            .iter()
            .map(|argument| self.build(argument))
            .collect::<Result<Vec<_>, _>>()?;
        let function = self
            .runtime
            .function(&mut self.ctx, package, name)
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let words = arguments
            .iter()
            .map(HeapRootedWord::get)
            .collect::<Vec<_>>();
        self.runtime.call_builtin(&mut self.ctx, function, &words)
    }

    fn call(&mut self, name: &str, arguments: &[Object<'_>]) -> Result<Word, ObjectError> {
        self.call_in("COMMON-LISP", name, arguments)
    }

    /// Every case must be refused as a call, not because the operator is missing.
    fn refuses(&mut self, cases: &[(&str, &[Object<'_>])]) {
        for (name, arguments) in cases {
            let result = self.call(name, arguments);
            assert!(
                matches!(result, Err(ref error) if *error != ObjectError::UndefinedFunction),
                "{name} {arguments:?}: {result:?}"
            );
            let _ = self.ctx.take_pending_lisp_error();
        }
    }

    fn translations(&mut self, host: Object<'_>, pairs: Object<'_>) -> Result<(), ObjectError> {
        self.call_in(
            "NCL-EXT",
            "LOGICAL-PATHNAME-TRANSLATIONS-SET",
            &[host, pairs],
        )
        .map(drop)
    }

    fn set_default(&mut self, value: Object<'_>) -> Result<(), ObjectError> {
        let value = self.build(&value)?;
        let variable = self.symbol("COMMON-LISP", "*DEFAULT-PATHNAME-DEFAULTS*")?;
        set_symbol_value(&mut self.ctx, variable, value.get())
    }

    fn text(&self, string: Word) -> Result<String, ObjectError> {
        (0..string_length(&self.ctx, string)?)
            .map(|index| string_ref(&self.ctx, string, index))
            .collect()
    }

    fn namestring(&mut self, pathname: Word) -> Result<String, ObjectError> {
        let function = self
            .runtime
            .function(&mut self.ctx, "COMMON-LISP", "NAMESTRING")
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let string = self
            .runtime
            .call_builtin(&mut self.ctx, function, &[pathname])?;
        self.text(string)
    }
}

/// A directory holding the regular file `plain`, removed on drop.
struct Fixture(PathBuf);

impl Fixture {
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let root = std::env::temp_dir().join(format!("ncl-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&root)?;
        std::fs::write(root.join("plain"), "x")?;
        Ok(Self(root))
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _cleanup = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn objects_that_name_no_file_are_refused() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let unary = [
        "PATHNAME",
        "NAMESTRING",
        "COMPILE-FILE-PATHNAME",
        "MERGE-PATHNAMES",
        "PATHNAME-VERSION",
        "PROBE-FILE",
        "TRUENAME",
        "DIRECTORY",
        "DELETE-FILE",
        "FILE-WRITE-DATE",
        "FILE-AUTHOR",
        "ENSURE-DIRECTORIES-EXIST",
        "WILD-PATHNAME-P",
        "TRANSLATE-LOGICAL-PATHNAME",
        "ENOUGH-NAMESTRING",
        "LOGICAL-PATHNAME",
    ];
    for name in unary {
        lisp.refuses(&[(name, &[Fixnum(3)]), (name, &[Condition("SIMPLE-ERROR")])]);
    }
    lisp.refuses(&[
        ("LOAD-LOGICAL-PATHNAME-TRANSLATIONS", &[Fixnum(3)]),
        ("LOGICAL-PATHNAME-TRANSLATIONS", &[Fixnum(3)]),
        ("FILE-ERROR-PATHNAME", &[Fixnum(3)]),
        ("RENAME-FILE", &[Fixnum(3), Text("/a")]),
        ("RENAME-FILE", &[Text("/"), Fixnum(3)]),
        ("MERGE-PATHNAMES", &[Text("a"), Fixnum(3)]),
        ("ENOUGH-NAMESTRING", &[Text("a"), Fixnum(3)]),
        ("PATHNAME-MATCH-P", &[Fixnum(3), Text("a")]),
        ("PATHNAME-MATCH-P", &[Text("a"), Fixnum(3)]),
        ("TRANSLATE-PATHNAME", &[Fixnum(3), Text("a"), Text("a")]),
        ("TRANSLATE-PATHNAME", &[Text("a"), Fixnum(3), Text("a")]),
        ("TRANSLATE-PATHNAME", &[Text("a"), Text("a"), Fixnum(3)]),
    ]);
    assert_eq!(
        lisp.translations(Fixnum(3), Nil),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn only_pathname_instances_are_pathnames() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    // SIMPLE-TYPE-ERROR has two direct superclasses, so the class walk visits a list.
    for object in [Fixnum(3), Text("/a"), Condition("SIMPLE-TYPE-ERROR")] {
        assert_eq!(lisp.call("PATHNAMEP", &[object])?, Word::NIL, "{object:?}");
    }
    Ok(())
}

#[test]
fn malformed_options_and_versions_are_refused() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    lisp.refuses(&[
        ("MERGE-PATHNAMES", &[Text("a"), Text("/b/"), Fixnum(-1)]),
        (
            "MERGE-PATHNAMES",
            &[Text("a"), Text("/b/"), Keyword("BOGUS")],
        ),
        ("MERGE-PATHNAMES", &[Text("a"), Text("/b/"), Text("1")]),
        ("MERGE-PATHNAMES", &[Text("a"), Text("/b/"), Nil, Nil]),
        (
            "ENSURE-DIRECTORIES-EXIST",
            &[Text("/x"), Keyword("VERBOSE")],
        ),
        (
            "ENSURE-DIRECTORIES-EXIST",
            &[Text("/x"), Keyword("BOGUS"), Nil],
        ),
        (
            "TRANSLATE-PATHNAME",
            &[Text("a"), Text("a"), Text("a"), Keyword("BOGUS")],
        ),
        (
            "TRANSLATE-LOGICAL-PATHNAME",
            &[Text("/a"), Keyword("BOGUS"), Nil],
        ),
        ("WILD-PATHNAME-P", &[Text("a"), Fixnum(3)]),
        ("WILD-PATHNAME-P", &[Text("a"), Symbol("CAR")]),
        ("WILD-PATHNAME-P", &[Text("a"), Keyword("BOGUS")]),
    ]);
    let accepted = lisp.call(
        "ENSURE-DIRECTORIES-EXIST",
        &[
            Text("/x"),
            Keyword("BOGUS"),
            Nil,
            Keyword("ALLOW-OTHER-KEYS"),
            Symbol("T"),
        ],
    )?;
    assert_eq!(lisp.namestring(accepted)?, "/x");
    Ok(())
}

#[test]
fn missing_and_misplaced_files_are_reported() -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new("file-errors")?;
    let mut lisp = Lisp::new()?;
    let plain = fixture.path("plain");
    let absent = fixture.path("absent");
    let below_a_file = fixture.path("plain/sub/f");
    let below_nothing = fixture.path("absent/f");
    let wild = fixture.path("*.x");
    let in_a_file = fixture.path("plain/*");
    let in_nothing = fixture.path("absent/*");

    assert_eq!(lisp.call("PROBE-FILE", &[Text(&absent)])?, Word::NIL);
    assert_eq!(lisp.call("DIRECTORY", &[Text(&absent)])?, Word::NIL);
    assert_eq!(lisp.call("DIRECTORY", &[Text(&in_nothing)])?, Word::NIL);
    assert_eq!(lisp.call("DIRECTORY", &[Text(&in_a_file)])?, Word::NIL);
    lisp.refuses(&[
        ("PROBE-FILE", &[Text(&wild)]),
        ("TRUENAME", &[Text(&absent)]),
        ("TRUENAME", &[Text(&below_a_file)]),
        ("DELETE-FILE", &[Text(&absent)]),
        ("FILE-WRITE-DATE", &[Text(&absent)]),
        ("FILE-AUTHOR", &[Text(&absent)]),
        ("FILE-AUTHOR", &[Text(&wild)]),
        ("RENAME-FILE", &[Text(&absent), Text(&plain)]),
        ("RENAME-FILE", &[Text(&plain), Text(&below_nothing)]),
        ("ENSURE-DIRECTORIES-EXIST", &[Text(&below_a_file)]),
        ("ENSURE-DIRECTORIES-EXIST", &[Text("/*/f")]),
    ]);
    assert!(Path::new(&plain).is_file(), "a refused rename moved it");
    Ok(())
}

/// The superuser may search the directory, and then the file is reported absent and the listing
/// is empty instead.
#[cfg(unix)]
#[test]
fn files_in_an_unsearchable_directory_are_reported() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("unsearchable")?;
    let mut lisp = Lisp::new()?;
    let locked = fixture.path("locked");
    let inside = fixture.path("locked/f");
    let listings = [fixture.path("locked/*"), fixture.path("*/*")];
    std::fs::create_dir(&locked)?;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))?;
    let results = ["TRUENAME", "FILE-AUTHOR"].map(|name| lisp.call(name, &[Text(&inside)]));
    let listed = listings
        .each_ref()
        .map(|listing| lisp.call("DIRECTORY", &[Text(listing)]));
    let readable = std::fs::read_dir(&locked).is_ok();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))?;
    assert_eq!(
        results,
        [Err(ObjectError::TypeError), Err(ObjectError::TypeError)]
    );
    let expected = if readable {
        Ok(Word::NIL)
    } else {
        Err(ObjectError::TypeError)
    };
    for (listing, result) in listings.iter().zip(listed) {
        assert_eq!(result, expected, "{listing}");
    }
    Ok(())
}

#[test]
fn an_empty_default_leaves_a_name_relative() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    lisp.set_default(Text(""))?;
    let absent = format!("../ncl-absent-{}", std::process::id());
    assert_eq!(lisp.call("DIRECTORY", &[Text(&absent)])?, Word::NIL);
    assert_eq!(lisp.call("PROBE-FILE", &[Text(&absent)])?, Word::NIL);
    Ok(())
}

#[test]
fn a_nil_default_means_the_current_directory() -> Result<(), Box<dyn Error>> {
    let mut lisp = Lisp::new()?;
    lisp.set_default(Nil)?;
    let current = std::env::current_dir()?;
    for (name, arguments, file) in [
        ("MERGE-PATHNAMES", &[Text("a.b")][..], "a.b"),
        ("MERGE-PATHNAMES", &[Text("a.b"), Nil], "a.b"),
        ("COMPILE-FILE-PATHNAME", &[Text("a.b")], "a.fasl"),
    ] {
        let pathname = lisp.call(name, arguments)?;
        let namestring = lisp.namestring(pathname)?;
        assert_eq!(Path::new(&namestring), current.join(file), "{name}");
    }
    let below = current.join("d").join("a.b").to_string_lossy().into_owned();
    for arguments in [&[Text(&below)][..], &[Text(&below), Nil]] {
        let shortened = lisp.call("ENOUGH-NAMESTRING", arguments)?;
        assert_eq!(lisp.text(shortened)?, "d/a.b");
    }
    Ok(())
}

#[test]
fn malformed_translation_lists_are_refused() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    let malformed: [Object<'_>; 6] = [
        Fixnum(3),
        List(&[Fixnum(1)]),
        List(&[Dotted(&[Text("A")], &Fixnum(3))]),
        Dotted(&[List(&[Text("A"), Text("B")])], &Fixnum(3)),
        List(&[List(&[Fixnum(3), Text("X")])]),
        List(&[List(&[Text("*"), Fixnum(3)])]),
    ];
    for pairs in malformed {
        lisp.translations(Text("BAD"), pairs)?;
        let result = lisp.call("TRANSLATE-LOGICAL-PATHNAME", &[Text("BAD:A;B.C")]);
        assert!(result.is_err(), "{pairs:?}: {result:?}");
        let _ = lisp.ctx.take_pending_lisp_error();
    }
    Ok(())
}

#[test]
fn untranslatable_names_are_refused() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    lisp.translations(Text("EMPTY"), Nil)?;
    lisp.translations(
        Text("LOOP"),
        List(&[List(&[Text("LOOP:**;*.*"), Text("LOOP:**;*.*")])]),
    )?;
    lisp.refuses(&[
        ("TRANSLATE-LOGICAL-PATHNAME", &[Text("EMPTY:A;B.C")]),
        ("TRANSLATE-LOGICAL-PATHNAME", &[Text("LOOP:A;B.C")]),
        ("DIRECTORY", &[Text("EMPTY:A;*.C")]),
        ("PROBE-FILE", &[Text("EMPTY:A;B.C")]),
        (
            "TRANSLATE-PATHNAME",
            &[Text("/a/b.c"), Text("/x/*.c"), Text("/z/*.o")],
        ),
        ("LOAD-LOGICAL-PATHNAME-TRANSLATIONS", &[Text("ABSENT")]),
        ("LOGICAL-PATHNAME-TRANSLATIONS", &[Text("ABSENT")]),
        ("LOGICAL-PATHNAME", &[Text("no-host")]),
        ("LOGICAL-PATHNAME", &[Text("ABSENT:A;B.C")]),
    ]);
    Ok(())
}

#[test]
fn wildcards_carry_the_parts_they_matched() -> Result<(), ObjectError> {
    let mut lisp = Lisp::new()?;
    lisp.translations(Text("HOST"), Nil)?;
    for (source, from, to, expected) in [
        ("/a/b.c", "/a/*.*", "/z/x-*.*", "/z/x-b.c"),
        ("/a/", "/a/", "/z/", "/z/"),
        ("HOST:A;.C", "HOST:**;*.*", "/z/*.*", "/z/.c"),
    ] {
        let pathname = lisp.call("TRANSLATE-PATHNAME", &[Text(source), Text(from), Text(to)])?;
        assert_eq!(lisp.namestring(pathname)?, expected, "{source}");
    }
    Ok(())
}
