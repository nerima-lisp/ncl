#![allow(missing_docs, clippy::expect_used, clippy::unwrap_used)]

use ncl_lib_format::{execute, parse};
use ncl_object::{Runtime, ThreadContext, Word, make_cons, make_string};
use ncl_printer::StringSink;

fn context() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("register context");
    (runtime, ctx)
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, value: &str) -> Word {
    make_string(ctx, runtime, &value.chars().collect::<Vec<_>>()).expect("string")
}

fn list(runtime: &Runtime, ctx: &mut ThreadContext, values: &[Word]) -> Word {
    values.iter().rev().copied().fold(Word::NIL, |tail, value| {
        make_cons(ctx, runtime, value, tail).expect("cons")
    })
}

#[test] // CLHS 22.3.6.2, 22.3.9.2
fn colon_escape_discards_the_current_justification_segment() {
    let (runtime, mut ctx) = context();
    let a = string(&runtime, &mut ctx, "a");
    let b = string(&runtime, &mut ctx, "b");
    let left = list(&runtime, &mut ctx, &[a]);
    let right = list(&runtime, &mut ctx, &[b]);
    let rows = list(&runtime, &mut ctx, &[left, right]);
    let control = parse("~:{~<~A~:^x~;~A~>!~}Q").expect("control");
    let mut sink = StringSink::new();

    assert_eq!(
        execute(&control, &[rows], &mut ctx, &runtime, &mut sink),
        Ok(1)
    );
    assert_eq!(sink.into_string(), "!!Q");
}

fn render(control: &str, arguments: &[Word]) -> Result<String, ncl_lib_format::FormatErrorKind> {
    let (runtime, mut ctx) = context();
    let control = parse(control).expect("control");
    let mut sink = StringSink::new();
    execute(&control, arguments, &mut ctx, &runtime, &mut sink)
        .map(|_| sink.into_string())
        .map_err(|error| error.kind)
}

#[test] // CLHS 22.3.6.2
fn escape_leaves_only_the_completed_clauses_to_justify() {
    for (control, expected) in [
        ("~<XXXXXX~^~>", ""),
        ("~<XXXXXX~;YYYYYYY~^~>", "XXXXXX"),
        ("~<~<XXXXXX~;YYYYYYY~^~>~>", "XXXXXX"),
        ("~<XXXXXX~;YYYYYYY~^~;ZZZZZ~>", "XXXXXX"),
        ("~6<abc~;def~^~>", "   abc"),
        ("~6@<abc~;def~^~>", "abc   "),
        ("~4<x~^~>", "    "),
        ("~4:@<x~^~>", "    "),
        ("~4<p~^~:;abc~>", "    "),
    ] {
        assert_eq!(render(control, &[]), Ok(expected.to_owned()), "{control:?}");
    }
}

#[test] // CLHS 22.3.6.2
fn uneven_padding_goes_to_the_later_gaps() {
    for (control, expected) in [
        ("~15,,,'*<AA~4T~;BBBB~;CCCC~>", "AA  *BBBB**CCCC"),
        ("~7:@<ab~>", "  ab   "),
        ("~6<a~;b~;c~>", "a b  c"),
    ] {
        assert_eq!(render(control, &[]), Ok(expected.to_owned()), "{control:?}");
    }
}

#[test] // CLHS 22.3.5.2
fn justification_rejects_pretty_printer_directives() {
    for control in [
        "~< ~W ~>",
        "~< ~_ ~>",
        "~< ~i ~>",
        "~<XXX~1,1:TYYY~>",
        "1~<X~<Y~:>Z~>2",
        "~<~(~_~)~>",
        "~<X~:;Y~>~W",
        "~w~<X~:;Y~>",
        "~<X~:;Y~>~_",
        "~_~<X~:;Y~>",
        "~<X~:;Y~>~I",
        "~i~<X~:;Y~>",
        "~<XXX~:;YYY~>ZZZ~4,5:tWWW",
        "AAAA~1,1:TBBB~<XXX~:;YYY~>ZZZ",
        "~<~:;~>~<~:>",
        "~<~:>~<~:;~>",
        "~{~<X~:;Y~>~:}~_",
    ] {
        let arguments = [Word::NIL, Word::NIL, Word::NIL];
        assert_eq!(
            render(control, &arguments),
            Err(ncl_lib_format::FormatErrorKind::InvalidDirectiveUse),
            "{control:?}"
        );
    }
}

#[test] // CLHS 22.3.5.2
fn justification_without_an_overflow_clause_may_share_a_string_with_layout() {
    for (control, expected) in [("~<a~;b~>~_", "ab"), ("~<a~:;b~>~4T|", "b   |")] {
        assert_eq!(render(control, &[]), Ok(expected.to_owned()), "{control:?}");
    }
}
