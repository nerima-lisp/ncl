//! Macroexpansion through `MacroCaller`, and local macro shadowing.
#![expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "integration tests assert on results"
)]

#[path = "support/forms.rs"]
mod forms;

use forms::{Fixture, intern, list};

use ncl_compiler_front::ast::{LocalMacro, SymbolMacro};
use ncl_compiler_front::{
    Declaration, Expr, FrontError, LambdaList, LexicalEnv, Literal, MacroCaller, SymbolRef,
    TypeSpecifier,
};
use ncl_object::{Runtime, ThreadContext, Word, set_symbol_macro};

/// A macro caller that returns `:GLOBAL` from a global macro and `:LOCAL` from
/// a local one, so a test can tell which path the expander took.
struct Marker;

impl Marker {
    fn marker(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Word {
        let quote = intern(ctx, runtime, "COMMON-LISP", "QUOTE");
        let marker = intern(ctx, runtime, "KEYWORD", name);
        list(ctx, runtime, &[quote, marker])
    }
}

impl MacroCaller for Marker {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Self::marker(ctx, runtime, "GLOBAL"))
    }

    fn call_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _definition: &ncl_compiler_front::LocalMacro,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Self::marker(ctx, runtime, "LOCAL"))
    }

    fn expand_type_specifier(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _specifier: Word,
    ) -> Result<Word, FrontError> {
        Ok(intern(ctx, runtime, "COMMON-LISP", "INTEGER"))
    }
}

/// Assert that an expression is the constant keyword `name`.
fn assert_marker(expr: Expr, name: &str) {
    match expr {
        Expr::Constant(Literal::Symbol(symbol)) => {
            assert_eq!(symbol.name, name);
            assert!(symbol.is_keyword());
        }
        other => panic!("expected the {name} marker, got {other:?}"),
    }
}

#[test]
fn a_global_macro_is_expanded_through_the_caller() {
    let mut f = Fixture::new();
    let macro_name = f.intern("COMMON-LISP-USER", "MY-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let argument = Word::fixnum(1);
    let form = f.list(&[macro_name, argument]);
    let mut caller = Marker;
    let expanded = f.expand_with(form, &mut caller).unwrap();
    assert_marker(expanded, "GLOBAL");
}

struct TrueMarker;

impl MacroCaller for TrueMarker {
    fn call_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Word::TRUE)
    }

    fn call_local_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _definition: &ncl_compiler_front::LocalMacro,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Word::TRUE)
    }

    fn expand_type_specifier(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _specifier: Word,
    ) -> Result<Word, FrontError> {
        Ok(Word::TRUE)
    }
}

#[test]
fn a_macro_expansion_can_be_the_true_literal() {
    let mut f = Fixture::new();
    let macro_name = f.intern("COMMON-LISP-USER", "TRUE-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    let mut caller = TrueMarker;

    assert_eq!(
        f.expand_with(form, &mut caller).unwrap(),
        Expr::Constant(Literal::T)
    );
}

#[test]
fn declared_type_specifiers_are_expanded_through_the_caller() {
    let mut f = Fixture::new();
    let type_specifier = f.user("TYPE-ALIAS");
    let variable = f.user("DECLARED-VARIABLE");
    let type_declaration = f.form("TYPE", &[type_specifier, variable]);
    let declare = f.form("DECLARE", &[type_declaration]);
    let mut caller = Marker;
    let registry = ncl_compiler_front::MacroRegistry::new();
    let mut expander = ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
    expander.set_caller(&mut caller);

    let declarations = expander.declarations(declare).unwrap();
    assert_eq!(
        declarations,
        vec![Declaration::Type {
            type_specifier: TypeSpecifier::new(Literal::Symbol(SymbolRef::interned(
                "COMMON-LISP",
                "INTEGER",
            ))),
            names: vec![SymbolRef::interned("COMMON-LISP-USER", "DECLARED-VARIABLE",)],
        }]
    );
}

#[test]
fn user_call_arguments_survive_gc_during_inherited_macro_lookup() {
    let mut f = Fixture::new();
    let operator_name = "GC-ROOTED-CALL-OPERATOR";
    let _ = f.user(operator_name);
    for _ in 0..3 {
        f.ctx.collect(true).expect("collection");
    }
    let operator = f.user(operator_name);
    let argument = f.user("GC-ROOTED-CALL-ARGUMENT");
    let form = f.list(&[operator, argument]);

    f.ctx.set_gc_stress(true);
    f.ctx.set_strict_forwarding(true);
    let expanded = f.expand(form).expect("expand user call");

    assert!(matches!(expanded, Expr::Call { .. }));
}

#[test]
fn a_macro_without_a_caller_reports_a_failure() {
    let mut f = Fixture::new();
    let macro_name = f.intern("COMMON-LISP-USER", "MY-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    assert!(matches!(
        f.expand(form),
        Err(FrontError::MacroExpansion { .. })
    ));
}

#[test]
fn a_local_macro_shadows_a_global_macro() {
    let mut f = Fixture::new();
    let macro_name = f.intern("COMMON-LISP-USER", "M");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let parameter = f.user("X");
    let lambda_list = f.list(&[parameter]);
    let definition = f.list(&[macro_name, lambda_list, parameter]);
    let definitions = f.list(&[definition]);
    let call = f.list(&[macro_name, Word::fixnum(1)]);
    let form = f.form("MACROLET", &[definitions, call]);
    let mut caller = Marker;
    let expanded = f.expand_with(form, &mut caller).unwrap();
    match expanded {
        Expr::Macrolet { body, .. } => assert_marker(body.into_iter().next().unwrap(), "LOCAL"),
        other => panic!("expected Macrolet, got {other:?}"),
    }
}

#[test]
fn a_symbol_macro_replaces_a_reference() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let expansion = Word::fixnum(1);
    let definition = f.list(&[name, expansion]);
    let definitions = f.list(&[definition]);
    let body = f.user("X");
    let form = f.form("SYMBOL-MACROLET", &[definitions, body]);
    match f.expand(form).unwrap() {
        Expr::SymbolMacrolet { body, .. } => {
            assert_eq!(body, vec![Expr::Constant(Literal::fixnum(1))]);
        }
        other => panic!("expected SymbolMacrolet, got {other:?}"),
    }
}

#[test]
fn a_symbol_macro_shadows_a_let_binding() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let binding = f.list(&[name, Word::fixnum(2)]);
    let bindings = f.list(&[binding]);
    let expansion = Word::fixnum(1);
    let definition = f.list(&[name, expansion]);
    let definitions = f.list(&[definition]);
    let body = f.user("X");
    let inner = f.form("SYMBOL-MACROLET", &[definitions, body]);
    let form = f.form("LET", &[bindings, inner]);
    match f.expand(form).unwrap() {
        Expr::Let { body, .. } => match &body[0] {
            Expr::SymbolMacrolet { body, .. } => {
                assert_eq!(body, &vec![Expr::Constant(Literal::fixnum(1))]);
            }
            other => panic!("expected SymbolMacrolet, got {other:?}"),
        },
        other => panic!("expected Let, got {other:?}"),
    }
}

#[test]
fn a_chain_of_symbol_macros_resolves() {
    let mut f = Fixture::new();
    let x = f.user("X");
    let y = f.user("Y");
    let first = f.list(&[x, y]);
    let second = f.list(&[y, Word::fixnum(1)]);
    let definitions = f.list(&[first, second]);
    let body = f.user("X");
    let form = f.form("SYMBOL-MACROLET", &[definitions, body]);
    match f.expand(form).unwrap() {
        Expr::SymbolMacrolet { body, .. } => {
            assert_eq!(body, vec![Expr::Constant(Literal::fixnum(1))]);
        }
        other => panic!("expected SymbolMacrolet, got {other:?}"),
    }
}

#[test]
fn setq_of_a_symbol_macro_is_rejected() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let definition = f.list(&[name, Word::fixnum(1)]);
    let definitions = f.list(&[definition]);
    let assignment = f.form("SETQ", &[name, Word::fixnum(2)]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    assert!(matches!(
        f.expand(form),
        Err(FrontError::MalformedForm { .. })
    ));
}

#[test]
fn an_inner_binding_hides_an_outer_local_definition() {
    let name = SymbolRef::interned("COMMON-LISP-USER", "N");
    let mut env = LexicalEnv::new();
    env.bind_symbol_macro(SymbolMacro {
        name: name.clone(),
        expansion: Expr::Constant(Literal::T),
    });
    env.bind_macro(LocalMacro {
        name: name.clone(),
        lambda_list: LambdaList::new(),
        declarations: Vec::new(),
        docstring: None,
        body: Vec::new(),
    });
    env.push_scope();
    assert!(env.lookup_symbol_macro(&name).is_some());
    assert!(env.lookup_macro(&name).is_some());
    env.bind_variable(name.clone(), None);
    env.bind_function(name.clone());
    assert!(env.lookup_symbol_macro(&name).is_none());
    assert!(env.lookup_macro(&name).is_none());
    env.pop_scope();
    assert!(env.lookup_symbol_macro(&name).is_some());
    assert!(env.lookup_macro(&name).is_some());
}

#[test]
fn setq_of_a_symbol_macro_assigns_through_its_expansion() {
    let mut f = Fixture::new();
    f.cl("SETF");
    let name = f.user("X");
    let cell = f.user("CELL");
    let place = f.form("CAR", &[cell]);
    let definition = f.list(&[name, place]);
    let definitions = f.list(&[definition]);
    let assignment = f.form("SETQ", &[name, Word::fixnum(2)]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    let expanded = f.expand(form).unwrap();
    let Expr::SymbolMacrolet { body, .. } = expanded else {
        panic!("expected SymbolMacrolet, got {expanded:?}");
    };
    assert!(
        matches!(body.as_slice(), [Expr::Progn(forms)] if matches!(forms.as_slice(), [Expr::Call { .. }]))
    );
}

#[test]
fn a_let_binding_shadows_an_outer_symbol_macro() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let definition = f.list(&[name, Word::fixnum(1)]);
    let definitions = f.list(&[definition]);
    let binding = f.list(&[name, Word::fixnum(10)]);
    let bindings = f.list(&[binding]);
    let assignment = f.form("SETQ", &[name, Word::fixnum(2)]);
    let inner = f.form("LET", &[bindings, assignment]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, inner]);
    let expanded = f.expand(form).unwrap();
    let Expr::SymbolMacrolet { body, .. } = expanded else {
        panic!("expected SymbolMacrolet, got {expanded:?}");
    };
    let [Expr::Let { body, .. }] = body.as_slice() else {
        panic!("expected LET, got {body:?}");
    };
    assert!(matches!(body.as_slice(), [Expr::Setq(_)]));
}

#[test]
fn a_macro_lambda_list_shadows_a_symbol_macro_in_its_defaults() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let whole = f.cl("&WHOLE");
    let pattern = f.list(&[name]);
    for binder in [vec![pattern], vec![whole, name]] {
        let optional = f.cl("&OPTIONAL");
        let other = f.user("Y");
        let parameter = f.list(&[other, name]);
        let mut elements = binder;
        elements.extend([optional, parameter]);
        let lambda_list = f.list(&elements);
        let macro_name = f.user("M");
        let macro_definition = f.list(&[macro_name, lambda_list, Word::NIL]);
        let macro_definitions = f.list(&[macro_definition]);
        let inner = f.form("MACROLET", &[macro_definitions, Word::NIL]);
        let definition = f.list(&[name, Word::fixnum(1)]);
        let definitions = f.list(&[definition]);
        let form = f.form("SYMBOL-MACROLET", &[definitions, inner]);
        let expanded = f.expand(form).unwrap();
        let Expr::SymbolMacrolet { body, .. } = expanded else {
            panic!("expected SymbolMacrolet, got {expanded:?}");
        };
        let [Expr::Macrolet { definitions, .. }] = body.as_slice() else {
            panic!("expected MACROLET, got {body:?}");
        };
        assert_eq!(
            definitions[0].lambda_list.optional[0].default,
            Some(Expr::Variable(SymbolRef::interned("COMMON-LISP-USER", "X")))
        );
    }
}

#[test]
fn assigning_a_self_referential_symbol_macro_is_rejected() {
    let mut f = Fixture::new();
    let name = f.user("X");
    let definition = f.list(&[name, name]);
    let definitions = f.list(&[definition]);
    let assignment = f.form("SETQ", &[name, Word::fixnum(2)]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    assert!(matches!(
        f.expand(form),
        Err(FrontError::MalformedForm { .. })
    ));
}

#[test]
fn setq_keeps_order_across_variables_and_symbol_macros() {
    let mut f = Fixture::new();
    f.cl("SETF");
    let name = f.user("X");
    let cell = f.user("CELL");
    let place = f.form("CAR", &[cell]);
    let definition = f.list(&[name, place]);
    let definitions = f.list(&[definition]);
    let before = f.user("A");
    let after = f.user("B");
    let one = Word::fixnum(1);
    let assignment = f.form("SETQ", &[before, one, name, one, after, one]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    let expanded = f.expand(form).unwrap();
    let Expr::SymbolMacrolet { body, .. } = expanded else {
        panic!("expected SymbolMacrolet, got {expanded:?}");
    };
    let [Expr::Progn(forms)] = body.as_slice() else {
        panic!("expected PROGN, got {body:?}");
    };
    assert!(matches!(
        forms.as_slice(),
        [Expr::Setq(_), Expr::Call { .. }, Expr::Setq(_)]
    ));
}
