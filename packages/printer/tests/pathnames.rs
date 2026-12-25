#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! How physical and logical pathnames print.

use ncl_object::{
    HeapRootedWord, Package, Runtime, ThreadContext, Word, make_instance, make_simple_vector,
    make_string, with_root,
};
use ncl_printer::{PrintError, PrintOptions, StringSink, write};

#[derive(Clone, Copy)]
enum Version {
    Absent,
    Number(i64),
    Keyword(&'static str),
}

fn printed_instance(class: &str, namestring: &str, options: &PrintOptions) -> String {
    print_instance(class, namestring, Version::Absent, Word::NIL, options).unwrap()
}

fn print_instance(
    class: &str,
    namestring: &str,
    version: Version,
    type_only: Word,
    options: &PrintOptions,
) -> Result<String, PrintError> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let class_object = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    runtime.define_class(&mut ctx, class, class_object).unwrap();
    let version = match version {
        Version::Absent => Word::NIL,
        Version::Number(number) => Word::fixnum(number),
        Version::Keyword(name) => {
            let package = runtime.find_package(&ctx, "KEYWORD").unwrap();
            let (keyword, _) = Package::from_word(package)
                .intern(&mut ctx, &runtime, name)
                .unwrap();
            keyword
        }
    };
    let version = HeapRootedWord::new(&ctx, version).unwrap();
    let characters = namestring.chars().collect::<Vec<_>>();
    let mut text = make_string(&mut ctx, &runtime, &characters).unwrap();
    let mut sink = StringSink::new();
    let printed = with_root(&mut ctx, &mut text, |ctx, text| {
        let class = runtime.class(ctx, class).unwrap();
        let slots = [*text, version.get(), type_only];
        let object = make_instance(ctx, &runtime, class, &slots)?;
        Ok(write(ctx, &runtime, object.into(), &mut sink, options))
    })
    .unwrap();
    printed.map(|()| sink.into_string())
}

#[test]
fn a_pathname_prints_as_its_namestring() {
    let escaped = PrintOptions::new().with_escape(true);
    let bare = PrintOptions::new().with_escape(false);
    let readable = PrintOptions::new().with_readably(true);
    for class in ["PATHNAME", "LOGICAL-PATHNAME"] {
        assert_eq!(
            printed_instance(class, "/tmp/a\"b", &escaped),
            "#P\"/tmp/a\\\"b\""
        );
        assert_eq!(printed_instance(class, "/tmp/a\"b", &bare), "/tmp/a\"b");
    }
    assert_eq!(
        printed_instance("PATHNAME", "/tmp/a", &readable),
        "#P\"/tmp/a\""
    );
}

#[test] // CLHS *PRINT-READABLY*: the reader makes a physical pathname of `#P`.
fn a_logical_pathname_has_no_readable_form() {
    let readable = PrintOptions::new().with_readably(true);
    let printed = print_instance(
        "LOGICAL-PATHNAME",
        "HOST:A.B",
        Version::Absent,
        Word::NIL,
        &readable,
    );
    assert!(matches!(printed, Err(PrintError::NotReadable(_))));
}

#[test] // CLHS *PRINT-READABLY*: the reader makes the name `.txt` of `#P".txt"`.
fn a_type_without_a_name_has_no_readable_form() {
    let options = PrintOptions::new();
    let print = |options| print_instance("PATHNAME", ".txt", Version::Absent, Word::TRUE, options);
    assert_eq!(print(&options).unwrap(), "#P\".txt\"");
    let readable = options.with_readably(true);
    assert!(matches!(print(&readable), Err(PrintError::NotReadable(_))));
    assert_eq!(
        printed_instance("PATHNAME", ".txt", &readable),
        "#P\".txt\""
    );
}

#[test] // CLHS *PRINT-READABLY*: the namestring does not show the version.
fn a_version_that_does_not_read_back_has_no_readable_form() {
    let options = PrintOptions::new();
    let readable = options.with_readably(true);
    for (version, reads_back) in [
        (Version::Absent, true),
        (Version::Keyword("NEWEST"), true),
        (Version::Keyword("WILD"), false),
        (Version::Number(3), false),
    ] {
        let print = |options| print_instance("PATHNAME", "a", version, Word::NIL, options);
        assert_eq!(print(&options).unwrap(), "#P\"a\"");
        let printed = print(&readable);
        if reads_back {
            assert_eq!(printed.unwrap(), "#P\"a\"");
        } else {
            assert!(matches!(printed, Err(PrintError::NotReadable(_))));
        }
    }
}

#[test]
fn an_instance_of_another_class_stays_unreadable() {
    let text = printed_instance("THING", "/tmp/a", &PrintOptions::new());
    assert!(text.starts_with("#<INSTANCE "), "{text}");
}
