#![expect(
    clippy::expect_used,
    reason = "Test setup uses expect to keep fixture failures local."
)]

use ncl_object::{Runtime, StringObject, ThreadContext, Word};

use super::parse_control_argument;
use crate::executor::FormatErrorKind;
use crate::model::ControlPart;

#[test] // CLHS 22.3.7.4
fn an_unreadable_control_argument_keeps_the_directive_location() {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("register context");
    let control = crate::parser::parse("~{~}").expect("control");
    let Some(ControlPart::Directive(directive)) = control.parts.first() else {
        panic!("the control string starts with a directive");
    };

    let error = parse_control_argument(&ctx, StringObject::from_word(Word::NIL), directive)
        .expect_err("NIL is not a string");

    assert_eq!(error.directive, Some('{'));
    assert!(matches!(error.kind, FormatErrorKind::Print(_)));
}
