//! Macroexpansion through `MacroCaller`, and local macro shadowing.
#![expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "integration tests assert on results"
)]

#[path = "support/forms.rs"]
mod forms;

use forms::{Fixture, intern, list};

use ncl_compiler_front::ast::SymbolMacro;
use ncl_compiler_front::{
    Declaration, Expr, FrontError, LexicalEnv, Literal, MacroBinding, MacroCaller, SymbolRef,
    TypeSpecifier, form,
};
use ncl_object::{Package, Runtime, ThreadContext, Word, cdr, set_symbol_macro};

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

    fn local_macro_lambda(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _definition: Word,
    ) -> Result<Word, FrontError> {
        let lambda = intern(ctx, runtime, "COMMON-LISP", "LAMBDA");
        Ok(list(ctx, runtime, &[lambda, Word::NIL]))
    }

    fn compile_local_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        _expander: &Expr,
    ) -> Result<Word, FrontError> {
        Ok(Word::NIL)
    }

    fn call_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _function: Word,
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

#[test]
fn registered_compiler_macros_expand_decline_and_propagate_errors() {
    let mut f = Fixture::new();
    f.cl("T");
    let macro_name = f.user("REGISTERED-EXPAND");
    let macro_name = ncl_object::HeapRootedWord::new(&f.ctx, macro_name).unwrap();
    let declined = f.user("REGISTERED-DECLINE");
    let declined = ncl_object::HeapRootedWord::new(&f.ctx, declined).unwrap();
    let failing = f.user("REGISTERED-FAIL");
    let failing = ncl_object::HeapRootedWord::new(&f.ctx, failing).unwrap();
    let form_expanded = f.list(&[macro_name.get(), Word::NIL]);
    let form_expanded = ncl_object::HeapRootedWord::new(&f.ctx, form_expanded).unwrap();
    let form_declined = f.list(&[declined.get(), Word::NIL]);
    let form_declined = ncl_object::HeapRootedWord::new(&f.ctx, form_declined).unwrap();
    let form_failing = f.list(&[failing.get(), Word::NIL]);
    let form_failing = ncl_object::HeapRootedWord::new(&f.ctx, form_failing).unwrap();
    let form_wrong_arity = f.list(&[macro_name.get()]);
    let form_wrong_arity = ncl_object::HeapRootedWord::new(&f.ctx, form_wrong_arity).unwrap();
    let mut registry = ncl_compiler_front::MacroRegistry::new();
    registry.insert(ncl_compiler_front::CompilerMacro {
        name: SymbolRef::interned("COMMON-LISP-USER", "REGISTERED-EXPAND"),
        arity: ncl_compiler_front::ArityPattern::new(1, Some(1)),
        expander: |_, _, _| Ok(Some(Word::TRUE)),
        feature: None,
    });
    registry.insert(ncl_compiler_front::CompilerMacro {
        name: SymbolRef::interned("COMMON-LISP-USER", "REGISTERED-DECLINE"),
        arity: ncl_compiler_front::ArityPattern::new(1, Some(1)),
        expander: |_, _, _| Ok(None),
        feature: None,
    });
    registry.insert(ncl_compiler_front::CompilerMacro {
        name: SymbolRef::interned("COMMON-LISP-USER", "REGISTERED-FAIL"),
        arity: ncl_compiler_front::ArityPattern::new(1, Some(1)),
        expander: |_, _, _| Err(FrontError::UnsupportedLiteral),
        feature: None,
    });
    let mut expander = ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
    assert_eq!(
        expander.expand(form_expanded.get()),
        Ok(Expr::Constant(Literal::T))
    );
    assert!(matches!(
        expander.expand(form_declined.get()),
        Ok(Expr::Call { .. })
    ));
    assert_eq!(
        expander.expand(form_failing.get()),
        Err(FrontError::UnsupportedLiteral)
    );
    assert!(matches!(
        expander.expand(form_wrong_arity.get()),
        Ok(Expr::Call { .. })
    ));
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

/// Keeps the name of the global macro that the expander called last.
#[derive(Default)]
struct CalledMacro(Option<SymbolRef>);

impl MacroCaller for CalledMacro {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        self.0 = Some(name.clone());
        Ok(Marker::marker(ctx, runtime, "GLOBAL"))
    }
}

#[test]
fn a_user_symbol_interned_before_the_standard_macro_calls_that_macro() {
    let mut f = Fixture::new();
    let operator = f.user("LATE-STANDARD-MACRO");
    let standard = f.cl("LATE-STANDARD-MACRO");
    assert_ne!(operator, standard);
    set_symbol_macro(&mut f.ctx, standard, true).unwrap();
    let form = f.list(&[operator]);
    let mut caller = CalledMacro::default();

    let expanded = f.expand_with(form, &mut caller).unwrap();

    assert_marker(expanded, "GLOBAL");
    assert_eq!(
        caller.0,
        Some(SymbolRef::interned("COMMON-LISP", "LATE-STANDARD-MACRO"))
    );
}

#[test]
fn a_call_of_a_user_function_adds_no_symbol_to_common_lisp() {
    let mut f = Fixture::new();
    let name = "USER-FUNCTION-WITHOUT-DEFINITION";
    let operator = f.user(name);
    let form = f.list(&[operator]);

    assert!(matches!(f.expand(form), Ok(Expr::Call { .. })));

    let common_lisp = f.runtime.ensure_package(&mut f.ctx, "COMMON-LISP").unwrap();
    assert_eq!(
        Package::from_word(common_lisp).find_symbol_by_name(&mut f.ctx, name),
        Ok(None)
    );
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

struct FailingCaller(FrontError);

impl MacroCaller for FailingCaller {
    fn call_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Err(self.0.clone())
    }
}

#[test]
fn compilation_preserves_macro_failures_without_a_condition() {
    let mut f = Fixture::new();
    let macro_name = f.user("FAILING-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    let errors = [
        FrontError::MacroExpansion {
            name: SymbolRef::interned("COMMON-LISP-USER", "FAILING-MACRO"),
            detail: "failure without condition".to_owned(),
        },
        FrontError::Object(ncl_object::ObjectError::NonLocalExit),
    ];
    for error in errors {
        for hold in [false, true] {
            let registry = ncl_compiler_front::MacroRegistry::new();
            let mut caller = FailingCaller(error.clone());
            let mut expander =
                ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
            expander.set_caller(&mut caller);
            expander.defer_macro_errors();
            if hold {
                expander.hold_constants();
            }
            assert_eq!(expander.expand(form), Err(error.clone()));
        }
    }
}

struct InvalidConditionCaller(Word);

impl MacroCaller for InvalidConditionCaller {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        _runtime: &Runtime,
        name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        ctx.set_pending_condition(self.0);
        Err(FrontError::MacroExpansion {
            name: name.clone(),
            detail: "invalid condition".to_owned(),
        })
    }
}

#[test]
fn compilation_propagates_failure_to_hold_a_macro_condition() {
    let mut f = Fixture::new();
    let macro_name = f.user("FAILING-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    let cell = ncl_object::make_value_cell(&mut f.ctx, &f.runtime, Word::NIL).unwrap();
    let mut caller = InvalidConditionCaller(cell);
    let registry = ncl_compiler_front::MacroRegistry::new();
    let mut expander = ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
    expander.set_caller(&mut caller);
    expander.defer_macro_errors();
    expander.hold_constants();

    assert_eq!(expander.expand(form), Err(FrontError::UnsupportedLiteral));
}

#[test]
fn compilation_defers_a_macro_condition_as_a_held_object() {
    let mut f = Fixture::new();
    ncl_conditions::register(&f.runtime, &mut f.ctx).unwrap();
    let macro_name = f.user("FAILING-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    let condition = ncl_conditions::make_typed_condition(
        &mut f.ctx,
        &f.runtime,
        ncl_conditions::ConditionIdentifier::ProgramError,
        &[],
    )
    .unwrap();
    let condition = ncl_object::HeapRootedWord::new(&f.ctx, condition.as_word()).unwrap();
    let mut caller = InvalidConditionCaller(condition.get());
    let registry = ncl_compiler_front::MacroRegistry::new();
    let mut expander = ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
    expander.set_caller(&mut caller);
    expander.defer_macro_errors();
    expander.hold_constants();

    let Expr::Call {
        operator,
        arguments,
    } = expander.expand(form).unwrap()
    else {
        panic!("expected a deferred ERROR call");
    };
    assert_eq!(
        operator,
        ncl_compiler_front::ast::Operator::Name(SymbolRef::interned("COMMON-LISP", "ERROR"))
    );
    let [Expr::Constant(Literal::Object { identity })] = arguments.as_slice() else {
        panic!("expected a held condition");
    };
    let objects: Vec<_> = expander.take_objects().collect();
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].0, *identity);
    assert_eq!(objects[0].1.get(), condition.get());
}

#[derive(Default)]
struct UnregisteringCaller(Option<ThreadContext>);

impl MacroCaller for UnregisteringCaller {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        _runtime: &Runtime,
        name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        self.0 = Some(std::mem::take(ctx));
        ctx.set_pending_condition(Word::NIL);
        Err(FrontError::MacroExpansion {
            name: name.clone(),
            detail: "unregistered context".to_owned(),
        })
    }
}

#[test]
fn compilation_propagates_failure_to_root_a_macro_condition() {
    let mut f = Fixture::new();
    let macro_name = f.user("FAILING-MACRO");
    set_symbol_macro(&mut f.ctx, macro_name, true).unwrap();
    let form = f.list(&[macro_name]);
    let mut caller = UnregisteringCaller::default();
    let registry = ncl_compiler_front::MacroRegistry::new();
    let mut expander = ncl_compiler_front::FormExpander::new(&mut f.ctx, &f.runtime, &registry);
    expander.set_caller(&mut caller);
    expander.defer_macro_errors();
    expander.hold_constants();

    assert_eq!(
        expander.expand(form),
        Err(FrontError::Object(ncl_object::ObjectError::Layout))
    );
    f.ctx = caller.0.take().unwrap();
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
    env.bind_macro(MacroBinding {
        name: name.clone(),
        function: None,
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

/// Records what the front end asks of the caller, and expands every local
/// macro to its own compiled function, a fixnum.
#[derive(Default)]
struct Recorder {
    compiled: Vec<(String, Expr)>,
    environments: Vec<Vec<Word>>,
}

impl MacroCaller for Recorder {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Marker::marker(ctx, runtime, "GLOBAL"))
    }

    fn local_macro_lambda(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        definition: Word,
    ) -> Result<Word, FrontError> {
        let body = form::list(ctx, definition)?;
        let lambda = intern(ctx, runtime, "COMMON-LISP", "LAMBDA");
        Ok(list(ctx, runtime, &[lambda, Word::NIL, body[2]]))
    }

    fn compile_local_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        name: &SymbolRef,
        expander: &Expr,
    ) -> Result<Word, FrontError> {
        self.compiled.push((name.name.clone(), expander.clone()));
        Ok(Word::fixnum(i64::try_from(self.compiled.len()).unwrap()))
    }

    fn call_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        function: Word,
        _form: Word,
        environment: Word,
    ) -> Result<Word, FrontError> {
        let mut functions = Vec::new();
        for entry in form::list(ctx, environment)? {
            let tail = cdr(ctx, entry)?;
            functions.push(cdr(ctx, tail)?);
        }
        self.environments.push(functions);
        Ok(function)
    }
}

fn compiled_body(recorder: &Recorder, index: usize) -> &Expr {
    match &recorder.compiled[index].1 {
        Expr::Lambda(lambda) => &lambda.body[0],
        other => panic!("expected a lambda, got {other:?}"),
    }
}

#[test]
fn an_expander_is_compiled_once_for_every_call() {
    let mut f = Fixture::new();
    let name = f.user("M");
    let definition = f.list(&[name, Word::NIL, Word::NIL]);
    let definitions = f.list(&[definition]);
    let call = f.list(&[name]);
    let form = f.form("MACROLET", &[definitions, call, call]);
    let mut caller = Recorder::default();
    match f.expand_with(form, &mut caller).unwrap() {
        Expr::Macrolet { body, .. } => {
            assert_eq!(body, vec![Expr::Constant(Literal::fixnum(1)); 2]);
        }
        other => panic!("expected Macrolet, got {other:?}"),
    }
    assert_eq!(caller.compiled.len(), 1);
    assert_eq!(caller.environments, vec![vec![Word::fixnum(1)]; 2]);
}

#[test]
fn an_expander_sees_outer_local_macros_but_not_its_siblings() {
    let mut f = Fixture::new();
    let (a, b) = (f.user("A"), f.user("B"));
    let call_a = f.list(&[a]);
    let outer = f.list(&[a, Word::NIL, Word::NIL]);
    let outer = f.list(&[outer]);
    let inner_a = f.list(&[a, Word::NIL, Word::NIL]);
    let inner_b = f.list(&[b, Word::NIL, call_a]);
    let inner = f.list(&[inner_a, inner_b]);
    let inner = f.form("MACROLET", &[inner, call_a]);
    let form = f.form("MACROLET", &[outer, inner]);
    let mut caller = Recorder::default();
    f.expand_with(form, &mut caller).unwrap();

    let names = caller.compiled.iter().map(|(name, _)| name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["A", "A", "B"]);
    // B's expander called the outer A, the first function compiled.
    assert_eq!(
        compiled_body(&caller, 2),
        &Expr::Constant(Literal::fixnum(1))
    );
    assert_eq!(
        caller.environments,
        [
            vec![Word::fixnum(1)],
            vec![Word::fixnum(3), Word::fixnum(2), Word::fixnum(1)],
        ]
    );
}

#[test]
fn an_expander_is_expanded_among_the_symbol_macros_around_it() {
    let mut f = Fixture::new();
    let (x, m) = (f.user("X"), f.user("M"));
    let symbol_macro = f.list(&[x, Word::fixnum(7)]);
    let symbol_macros = f.list(&[symbol_macro]);
    let definition = f.list(&[m, Word::NIL, x]);
    let definitions = f.list(&[definition]);
    let inner = f.form("MACROLET", &[definitions]);
    let form = f.form("SYMBOL-MACROLET", &[symbol_macros, inner]);
    let mut caller = Recorder::default();
    f.expand_with(form, &mut caller).unwrap();
    assert_eq!(
        compiled_body(&caller, 0),
        &Expr::Constant(Literal::fixnum(7))
    );
}
