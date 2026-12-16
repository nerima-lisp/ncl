//! Non-local return analysis for IR v2 control lowering.

#[path = "analysis/go.rs"]
mod go;
#[path = "analysis/returns.rs"]
mod returns;
#[path = "analysis/unwind.rs"]
mod unwind;

use crate::ast::Expr;
use crate::symbols::SymbolRef;

pub(super) fn body_has_nested_return(forms: &[Expr], name: &SymbolRef) -> bool {
    forms.iter().any(|form| returns::nested_return(form, name))
        || (forms
            .iter()
            .any(|form| unwind::mentions_return_from(form, name))
            && forms.iter().any(unwind::has_unwind_protect))
}

pub(super) fn body_requires_escaping_go(forms: &[Expr], name: &SymbolRef) -> bool {
    forms.iter().any(|form| go::nested_go(form, name))
        || forms
            .iter()
            .any(|form| unwind::go_exits_unwind_protect(form, name))
}

/// Whether a lambda must carry the hidden tag for a lexical exit. This is
/// intentionally conservative: carrying an unused tag is cheaper than
/// turning a valid closure exit into a stale symbol lookup.
pub(super) fn mentions_exit(forms: &[Expr], name: &SymbolRef) -> bool {
    forms.iter().any(|form| {
        returns::contains_return(form, name)
            || returns::nested_return(form, name)
            || go::contains_go(form, name)
    })
}

pub(super) fn lambda_mentions_exit(lambda: &crate::ast::LambdaExpr, name: &SymbolRef) -> bool {
    returns::lambda_forms(lambda).any(|form| mentions_exit(std::slice::from_ref(form), name))
}

#[cfg(test)]
mod tests {
    use super::body_requires_escaping_go;
    use crate::ast::{
        Expr, FunctionDesignator, LambdaExpr, LetBinding, LocalFunction, Operator, TagbodyItem,
    };
    use crate::lambda_list::LambdaList;
    use crate::literal::Literal;
    use crate::symbols::SymbolRef;
    use crate::types::TypeSpecifier;

    fn lambda(body: Expr) -> LambdaExpr {
        LambdaExpr {
            lambda_list: LambdaList::new(),
            declarations: Vec::new(),
            docstring: None,
            body: vec![body],
        }
    }

    fn forms_scopes(child: &Expr) -> Vec<(&'static str, Expr)> {
        let name = SymbolRef::interned("COMMON-LISP-USER", "X");
        vec![
            ("progn", Expr::Progn(vec![child.clone()])),
            (
                "locally",
                Expr::Locally {
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "macrolet",
                Expr::Macrolet {
                    definitions: vec![],
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "symbol-macrolet",
                Expr::SymbolMacrolet {
                    definitions: vec![],
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "block",
                Expr::Block {
                    name: name.clone(),
                    body: vec![child.clone()],
                },
            ),
            (
                "eval-when",
                Expr::EvalWhen {
                    situations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "let-initializer",
                Expr::Let {
                    sequential: false,
                    bindings: vec![LetBinding {
                        name: name.clone(),
                        value: Some(child.clone()),
                    }],
                    declarations: vec![],
                    body: vec![],
                },
            ),
            (
                "let-body",
                Expr::Let {
                    sequential: false,
                    bindings: vec![],
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            ("setq", Expr::Setq(vec![(name, child.clone())])),
        ]
    }

    fn forms_control(child: &Expr) -> Vec<(&'static str, Expr)> {
        let name = SymbolRef::interned("COMMON-LISP-USER", "X");
        let nil = Expr::Constant(Literal::Nil);
        vec![
            (
                "if-test",
                Expr::If {
                    test: Box::new(child.clone()),
                    then: Box::new(nil.clone()),
                    otherwise: None,
                },
            ),
            (
                "if-then",
                Expr::If {
                    test: Box::new(nil.clone()),
                    then: Box::new(child.clone()),
                    otherwise: None,
                },
            ),
            (
                "if-else",
                Expr::If {
                    test: Box::new(nil.clone()),
                    then: Box::new(nil.clone()),
                    otherwise: Some(Box::new(child.clone())),
                },
            ),
            (
                "tagbody",
                Expr::Tagbody(vec![
                    TagbodyItem::Tag(name),
                    TagbodyItem::Form(child.clone()),
                ]),
            ),
            (
                "catch-tag",
                Expr::Catch {
                    tag: Box::new(child.clone()),
                    body: vec![],
                },
            ),
            (
                "catch-body",
                Expr::Catch {
                    tag: Box::new(nil.clone()),
                    body: vec![child.clone()],
                },
            ),
            (
                "unwind-protected",
                Expr::UnwindProtect {
                    protected: Box::new(child.clone()),
                    cleanup: vec![],
                },
            ),
            (
                "unwind-cleanup",
                Expr::UnwindProtect {
                    protected: Box::new(nil),
                    cleanup: vec![child.clone()],
                },
            ),
        ]
    }

    fn forms_values(child: &Expr) -> Vec<(&'static str, Expr)> {
        let name = SymbolRef::interned("COMMON-LISP-USER", "X");
        let nil = Expr::Constant(Literal::Nil);
        vec![
            (
                "progv-symbols",
                Expr::Progv {
                    symbols: Box::new(child.clone()),
                    values: Box::new(nil.clone()),
                    body: vec![],
                },
            ),
            (
                "progv-values",
                Expr::Progv {
                    symbols: Box::new(nil.clone()),
                    values: Box::new(child.clone()),
                    body: vec![],
                },
            ),
            (
                "progv-body",
                Expr::Progv {
                    symbols: Box::new(nil.clone()),
                    values: Box::new(nil.clone()),
                    body: vec![child.clone()],
                },
            ),
            (
                "return-value",
                Expr::ReturnFrom {
                    name,
                    value: Some(Box::new(child.clone())),
                },
            ),
            (
                "throw-tag",
                Expr::Throw {
                    tag: Box::new(child.clone()),
                    value: Box::new(nil.clone()),
                },
            ),
            (
                "throw-value",
                Expr::Throw {
                    tag: Box::new(nil.clone()),
                    value: Box::new(child.clone()),
                },
            ),
            (
                "mvc-function",
                Expr::MultipleValueCall {
                    function: Box::new(child.clone()),
                    arguments: vec![],
                },
            ),
            (
                "mvc-argument",
                Expr::MultipleValueCall {
                    function: Box::new(nil.clone()),
                    arguments: vec![child.clone()],
                },
            ),
            (
                "mvp-first",
                Expr::MultipleValueProg1 {
                    first: Box::new(child.clone()),
                    forms: vec![],
                },
            ),
            (
                "mvp-body",
                Expr::MultipleValueProg1 {
                    first: Box::new(nil),
                    forms: vec![child.clone()],
                },
            ),
        ]
    }

    fn forms_functions(child: &Expr) -> Vec<(&'static str, Expr)> {
        let name = SymbolRef::interned("COMMON-LISP-USER", "X");
        let function = LocalFunction {
            name: name.clone(),
            lambda: lambda(child.clone()),
        };
        vec![
            (
                "the",
                Expr::The {
                    type_specifier: TypeSpecifier::new(Literal::T),
                    value: Box::new(child.clone()),
                },
            ),
            (
                "load-time-value",
                Expr::LoadTimeValue {
                    form: Box::new(child.clone()),
                    read_only: false,
                },
            ),
            (
                "call-argument",
                Expr::Call {
                    operator: Operator::Name(name),
                    arguments: vec![child.clone()],
                },
            ),
            (
                "flet-body",
                Expr::Flet {
                    definitions: vec![],
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "labels-body",
                Expr::Labels {
                    definitions: vec![],
                    declarations: vec![],
                    body: vec![child.clone()],
                },
            ),
            (
                "flet-definition",
                Expr::Flet {
                    definitions: vec![function.clone()],
                    declarations: vec![],
                    body: vec![],
                },
            ),
            (
                "labels-definition",
                Expr::Labels {
                    definitions: vec![function],
                    declarations: vec![],
                    body: vec![],
                },
            ),
        ]
    }

    fn forms_with_child(child: &Expr) -> Vec<(&'static str, Expr)> {
        forms_scopes(child)
            .into_iter()
            .chain(forms_control(child))
            .chain(forms_values(child))
            .chain(forms_functions(child))
            .collect()
    }

    #[test]
    fn go_analysis_follows_expression_children_and_respects_target() {
        let target = SymbolRef::interned("COMMON-LISP-USER", "TARGET");
        let other = SymbolRef::interned("COMMON-LISP-USER", "OTHER");
        for (tag, expected) in [(target.clone(), true), (other, false)] {
            let direct = Expr::Go { tag };
            for (case, form) in forms_with_child(&direct) {
                assert_eq!(
                    super::go::contains_go(&form, &target),
                    expected,
                    "contains {case}"
                );
            }
            let nested = Expr::Function(FunctionDesignator::Lambda(Box::new(lambda(direct))));
            for (case, form) in forms_with_child(&nested) {
                assert_eq!(
                    super::go::nested_go(&form, &target),
                    expected,
                    "nested {case}"
                );
            }
        }
    }

    #[test]
    fn nested_tagbody_shadows_outer_go_target() {
        let target = SymbolRef::interned("COMMON-LISP-USER", "START");
        let other = SymbolRef::interned("COMMON-LISP-USER", "OTHER");
        let nested = Expr::Lambda(Box::new(LambdaExpr {
            lambda_list: LambdaList::new(),
            declarations: Vec::new(),
            docstring: None,
            body: vec![Expr::Go {
                tag: target.clone(),
            }],
        }));
        let shadowed = Expr::Tagbody(vec![
            TagbodyItem::Tag(target.clone()),
            TagbodyItem::Form(nested.clone()),
        ]);
        let unshadowed = Expr::Tagbody(vec![TagbodyItem::Tag(other), TagbodyItem::Form(nested)]);
        assert!(!body_requires_escaping_go(&[shadowed], &target));
        assert!(body_requires_escaping_go(&[unshadowed], &target));
    }
}
