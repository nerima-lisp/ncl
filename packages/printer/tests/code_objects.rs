//! A code object prints in the opaque form.

#![expect(clippy::unwrap_used, reason = "Tests assert on printer output.")]

use ncl_object::{Runtime, ThreadContext, Word, make_code_object, string_length, string_ref};
use ncl_printer::{PrintOptions, write_to_string};

#[test]
fn a_code_object_prints_opaquely() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL).unwrap();
    let options = PrintOptions::from_specials(&mut ctx, &runtime);
    let text = write_to_string(&mut ctx, &runtime, code.as_word(), &options).unwrap();
    let text: String = (0..string_length(&ctx, text).unwrap())
        .map(|index| string_ref(&ctx, text, index).unwrap())
        .collect();
    assert!(text.starts_with("#<CODE"), "{text}");
}
