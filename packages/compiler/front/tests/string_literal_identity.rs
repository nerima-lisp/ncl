//! A string object keeps one identity across every reference in a form.

use ncl_compiler_front::{Expr, FormExpander, Literal, MacroRegistry, lower_toplevel};
use ncl_ir::{Constant, verify};
use ncl_object::{Runtime, ThreadContext};
use ncl_reader::{ReadOptions, read_from_string};

fn expand(source: &str) -> Expr {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_reader::register(&runtime).unwrap_or_else(|error| panic!("reader: {error:?}"));
    let options = ReadOptions::standard(&mut ctx, &runtime)
        .unwrap_or_else(|error| panic!("options: {error:?}"));
    let form = read_from_string(&mut ctx, &runtime, source, &options)
        .unwrap_or_else(|error| panic!("read: {error:?}"))
        .unwrap_or_else(|| panic!("no form in {source}"));
    let registry = MacroRegistry::new();
    FormExpander::new(&mut ctx, &runtime, &registry)
        .expand(form)
        .unwrap_or_else(|error| panic!("expand: {error:?}"))
}

/// The identities of the shared string objects in the lowered entry function.
fn string_identities(expr: &Expr) -> Vec<u32> {
    let lowered = lower_toplevel(expr).unwrap_or_else(|error| panic!("lower: {error:?}"));
    assert!(verify(&lowered.entry).is_ok());
    lowered
        .entry
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::LiteralObject { identity, .. } => Some(*identity),
            _ => None,
        })
        .collect()
}

#[test]
fn a_labelled_string_lowers_to_one_shared_object() {
    let expr = expand(r##"(common-lisp::progn #1="ab" #1#)"##);
    let Expr::Progn(forms) = &expr else {
        panic!("expected progn, got {expr:?}");
    };
    assert!(matches!(
        forms.as_slice(),
        [
            Expr::Constant(Literal::SharedString { identity: first, characters }),
            Expr::Constant(Literal::SharedString { identity: second, .. }),
        ] if first == second && characters == &['a', 'b']
    ));
    assert_eq!(string_identities(&expr).len(), 1);
}

#[test]
fn distinct_strings_with_equal_text_stay_distinct() {
    let identities = string_identities(&expand(r#"(common-lisp::progn "ab" "ab")"#));
    assert_eq!(identities.len(), 2);
    assert_ne!(identities.first(), identities.last());
}

#[test]
fn a_string_inside_quoted_structure_shares_its_identity() {
    let identities = string_identities(&expand(r##"(common-lisp::progn '(#1="ab" . #1#) #1#)"##));
    assert_eq!(identities.len(), 1);
}

#[test]
fn a_string_without_identity_lowers_to_utf8_bytes() {
    let text = || Literal::String(vec!['a', 'λ']);
    for datum in [
        text(),
        Literal::Cons(Box::new(text()), Box::new(Literal::Nil)),
    ] {
        let lowered = lower_toplevel(&Expr::Constant(datum))
            .unwrap_or_else(|error| panic!("lower: {error:?}"));
        assert!(verify(&lowered.entry).is_ok());
        assert!(
            lowered
                .entry
                .constants
                .contains(&Constant::StringBytes("aλ".as_bytes().to_vec()))
        );
    }
}
