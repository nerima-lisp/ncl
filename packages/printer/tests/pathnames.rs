#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! How physical and logical pathnames print.

use ncl_object::{
    Runtime, ThreadContext, Word, make_instance, make_simple_vector, make_string, with_root,
};
use ncl_printer::{PrintError, PrintOptions, StringSink, write};

fn printed_instance(class: &str, namestring: &str, options: &PrintOptions) -> String {
    print_instance(class, namestring, Word::NIL, options).unwrap()
}

fn print_instance(
    class: &str,
    namestring: &str,
    type_only: Word,
    options: &PrintOptions,
) -> Result<String, PrintError> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let class_object = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    runtime.define_class(&mut ctx, class, class_object).unwrap();
    let characters = namestring.chars().collect::<Vec<_>>();
    let mut text = make_string(&mut ctx, &runtime, &characters).unwrap();
    let mut sink = StringSink::new();
    let printed = with_root(&mut ctx, &mut text, |ctx, text| {
        let class = runtime.class(ctx, class).unwrap();
        let object = make_instance(ctx, &runtime, class, &[*text, Word::NIL, type_only])?;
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
    assert!(matches!(
        print_instance("LOGICAL-PATHNAME", "HOST:A.B", Word::NIL, &readable),
        Err(PrintError::NotReadable(_))
    ));
}

#[test] // CLHS *PRINT-READABLY*: the reader makes the name `.txt` of `#P".txt"`.
fn a_type_without_a_name_has_no_readable_form() {
    let options = PrintOptions::new();
    let printed = print_instance("PATHNAME", ".txt", Word::TRUE, &options);
    assert_eq!(printed.unwrap(), "#P\".txt\"");
    let readable = options.with_readably(true);
    assert!(matches!(
        print_instance("PATHNAME", ".txt", Word::TRUE, &readable),
        Err(PrintError::NotReadable(_))
    ));
    assert_eq!(
        printed_instance("PATHNAME", ".txt", &readable),
        "#P\".txt\""
    );
}

#[test]
fn an_instance_of_another_class_stays_unreadable() {
    let text = printed_instance("THING", "/tmp/a", &PrintOptions::new());
    assert!(text.starts_with("#<INSTANCE "), "{text}");
}
