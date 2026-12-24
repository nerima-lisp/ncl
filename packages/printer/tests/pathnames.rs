#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

//! How physical and logical pathnames print.

use ncl_object::{
    Runtime, ThreadContext, Word, make_instance, make_simple_vector, make_string, with_root,
};
use ncl_printer::{PrintOptions, StringSink, write};

fn printed_instance(class: &str, namestring: &str, options: &PrintOptions) -> String {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let class_object = make_simple_vector(&mut ctx, &runtime, &[]).unwrap();
    runtime.define_class(&mut ctx, class, class_object).unwrap();
    let characters = namestring.chars().collect::<Vec<_>>();
    let mut text = make_string(&mut ctx, &runtime, &characters).unwrap();
    let mut sink = StringSink::new();
    with_root(&mut ctx, &mut text, |ctx, text| {
        let class = runtime.class(ctx, class).unwrap();
        let object = make_instance(ctx, &runtime, class, &[*text, Word::NIL])?;
        write(ctx, &runtime, object.into(), &mut sink, options).unwrap();
        Ok(())
    })
    .unwrap();
    sink.into_string()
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
        assert_eq!(printed_instance(class, "/tmp/a", &readable), "#P\"/tmp/a\"");
    }
}

#[test]
fn an_instance_of_another_class_stays_unreadable() {
    let text = printed_instance("THING", "/tmp/a", &PrintOptions::new());
    assert!(text.starts_with("#<INSTANCE "), "{text}");
}
