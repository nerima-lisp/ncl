//! Reading while `*read-suppress*` is true (CLHS 2.4.8 and the variable's page).

use ncl_object::Word;
use ncl_reader::ReadError;

use crate::support::Lisp;

#[test]
fn every_standard_dispatch_macro_is_skipped() {
    let mut lisp = Lisp::new();
    for text in [
        "#'x",
        "#5'x",
        "#(1 . 2)",
        "#1(1 2)",
        "#*12",
        "#1*0101",
        "#:a:b",
        "#3:x",
        "#.(car 1)",
        "#4.x",
        "#b2",
        "#3b1",
        "#o9",
        "#8o1",
        "#xzz",
        "#2x1",
        "#d1.5",
        "#rxx",
        "#99r1",
        "#1r1",
        "#c(1)",
        "#C1",
        "#2c(1 2)",
        "#a(1 2)",
        "#3a1",
        "#s(nothing :x)",
        "#4s1",
        "#p1",
        "#3p\"a\"",
        "#1=a",
        "#=a",
        "#1#",
        "##",
        "#\\notacharacter",
        "#\\(",
        "#3\\a",
        "#99999999999999999999=a",
        "#99999999999999999999#",
    ] {
        let form = lisp.read_suppressed(text);
        assert_eq!(form.unwrap().get(), Word::NIL, "{text}");
    }
}

#[test]
fn a_skipped_dispatch_macro_consumes_exactly_its_own_syntax() {
    let mut lisp = Lisp::new();
    let last = lisp.symbol("KEYWORD", "LAST");
    for text in [
        "#'x",
        "#(1 (2) 3)",
        "#*102",
        "#:a:b",
        "#.(x)",
        "#b2",
        "#99r1",
        "#c (1)",
        "#a (1 2)",
        "#s (x)",
        "#p \"a\"",
        "#1= a",
        "#1#",
        "##",
        "#\\Space",
        "#\\)",
        "(a . b . c)",
        "(. a)",
        "a:b:c",
        "none:such",
        "1/0",
        "...",
    ] {
        let text = format!("(#+none-such {text} :last)");
        let form = lisp.read(&text).unwrap();
        assert_eq!(lisp.show(form.get()), "(LAST)", "{text}");
        let first = ncl_object::car(&lisp.ctx, form.get());
        assert_eq!(first, Ok(last.get()), "{text}");
    }
}

#[test]
fn a_skipped_conditional_or_comment_ignores_its_numeric_argument() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("(#+none-such (#2|c|#) 1)", "(1)"),
        ("(#+none-such #2|c|# a 1)", "(1)"),
        ("(#+none-such #1+none-such a b 1)", "(1)"),
        ("(#+none-such #1-none-such a 1)", "(1)"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
    for text in ["#1+x a", "#1-x a", "#2|c|#"] {
        assert!(
            matches!(lisp.read(text), Err(ReadError::InvalidNumber(_))),
            "{text}"
        );
    }
}

#[test]
fn an_undefined_or_unfinished_dispatch_macro_is_still_an_error() {
    let mut lisp = Lisp::new();
    for text in ["#z", "#3z", "#<x>", "#3<", "#)", "# "] {
        assert!(
            matches!(
                lisp.read_suppressed(text),
                Err(ReadError::UndefinedDispatchMacro(_))
            ),
            "{text}"
        );
    }
    for text in ["#", "#'", "#(1", "#.", "#=", "#\\", "#c", "#1a", "#s", "#p"] {
        assert_eq!(
            lisp.read_suppressed(text).err(),
            Some(ReadError::UnexpectedEof),
            "{text}"
        );
    }
}
