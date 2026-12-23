use crate::ast::{Expr, FunctionDesignator, LambdaExpr, Operator, TagbodyItem};
use crate::symbols::SymbolRef;

use super::go::contains_go;
use super::returns::lambda_forms;

pub(super) fn go_exits_unwind_protect(expr: &Expr, name: &SymbolRef) -> bool {
    match expr {
        Expr::UnwindProtect { protected, cleanup } => {
            contains_go(protected, name) || cleanup.iter().any(|form| contains_go(form, name))
        }
        Expr::Lambda(lambda) | Expr::Function(FunctionDesignator::Lambda(lambda)) => {
            go_exits_in_forms(&lambda.body, name)
        }
        Expr::Call {
            operator,
            arguments,
        } => {
            matches!(operator, Operator::Lambda(lambda) if go_exits_in_forms(&lambda.body, name))
                || go_exits_in_forms(arguments, name)
        }
        Expr::Flet {
            definitions, body, ..
        }
        | Expr::Labels {
            definitions, body, ..
        } => {
            definitions
                .iter()
                .any(|definition| go_exits_in_forms(&definition.lambda.body, name))
                || go_exits_in_forms(body, name)
        }
        Expr::Progn(forms)
        | Expr::Locally { body: forms, .. }
        | Expr::Macrolet { body: forms, .. }
        | Expr::SymbolMacrolet { body: forms, .. } => go_exits_in_forms(forms, name),
        Expr::Let { bindings, body, .. } => {
            bindings
                .iter()
                .filter_map(|binding| binding.value.as_ref())
                .any(|form| go_exits_unwind_protect(form, name))
                || go_exits_in_forms(body, name)
        }
        Expr::Setq(bindings) => bindings
            .iter()
            .any(|(_, form)| go_exits_unwind_protect(form, name)),
        Expr::If {
            test,
            then,
            otherwise,
        } => {
            go_exits_unwind_protect(test, name)
                || go_exits_unwind_protect(then, name)
                || otherwise
                    .as_deref()
                    .is_some_and(|form| go_exits_unwind_protect(form, name))
        }
        Expr::Block { body, .. } | Expr::EvalWhen { body, .. } => go_exits_in_forms(body, name),
        Expr::Tagbody(items) => {
            !items
                .iter()
                .any(|item| matches!(item, TagbodyItem::Tag(tag) if tag == name))
                && items.iter().any(|item| match item {
                    TagbodyItem::Tag(_) => false,
                    TagbodyItem::Form(form) => go_exits_unwind_protect(form, name),
                })
        }
        Expr::Catch { tag, body } => {
            go_exits_unwind_protect(tag, name) || go_exits_in_forms(body, name)
        }
        Expr::Progv {
            symbols,
            values,
            body,
        } => {
            go_exits_unwind_protect(symbols, name)
                || go_exits_unwind_protect(values, name)
                || go_exits_in_forms(body, name)
        }
        Expr::ReturnFrom { value, .. } => value
            .as_deref()
            .is_some_and(|form| go_exits_unwind_protect(form, name)),
        Expr::Throw { tag, value } => {
            go_exits_unwind_protect(tag, name) || go_exits_unwind_protect(value, name)
        }
        Expr::MultipleValueCall {
            function,
            arguments,
        } => go_exits_unwind_protect(function, name) || go_exits_in_forms(arguments, name),
        Expr::MultipleValueProg1 { first, forms } => {
            go_exits_unwind_protect(first, name) || go_exits_in_forms(forms, name)
        }
        Expr::The { value, .. } => go_exits_unwind_protect(value, name),
        Expr::LoadTimeValue { form, .. } => go_exits_unwind_protect(form, name),
        Expr::Constant(_)
        | Expr::Variable(_)
        | Expr::Go { .. }
        | Expr::Function(FunctionDesignator::Name(_)) => false,
    }
}

fn go_exits_in_forms(forms: &[Expr], name: &SymbolRef) -> bool {
    forms.iter().any(|form| go_exits_unwind_protect(form, name))
}
/// Whether `expr` contains, at any depth, a `(return-from name ...)`.
///
/// Unlike [`nested_return`]/[`contains_return`] (which only look inside a
/// nested lambda, since that is the only case that forces a native
/// non-local exit when nothing else is involved), this also looks inside
/// ordinary control forms so it can be combined with [`has_unwind_protect`]:
/// a `return-from` that must unwind past an `unwind-protect`'s cleanup needs
/// the escaping (`catch`/`throw`-backed) lowering even when it never crosses
/// a closure boundary, because the fast, same-function jump used otherwise
/// does not run cleanup forms.
pub(super) fn mentions_return_from(expr: &Expr, name: &SymbolRef) -> bool {
    matches!(expr, Expr::ReturnFrom { name: target, .. } if target == name)
        || any_subform(expr, &|form| mentions_return_from(form, name))
}

/// Whether `expr` contains, at any depth (including inside nested lambdas),
/// an `unwind-protect`. A conservative over-approximation is fine here: the
/// only effect of a false positive is choosing the (always-correct)
/// escaping lowering when the simpler local-jump one would also have
/// worked.
pub(super) fn has_unwind_protect(expr: &Expr) -> bool {
    matches!(expr, Expr::UnwindProtect { .. }) || any_subform(expr, &has_unwind_protect)
}

/// Whether any immediate subform of `expr` satisfies `predicate`.
fn any_subform(expr: &Expr, predicate: &dyn Fn(&Expr) -> bool) -> bool {
    let any = |forms: &[Expr]| forms.iter().any(predicate);
    let in_lambda = |lambda: &LambdaExpr| lambda_forms(lambda).any(predicate);
    match expr {
        Expr::Lambda(lambda) | Expr::Function(FunctionDesignator::Lambda(lambda)) => {
            in_lambda(lambda)
        }
        Expr::Call {
            operator,
            arguments,
        } => matches!(operator, Operator::Lambda(lambda) if in_lambda(lambda)) || any(arguments),
        Expr::Flet {
            definitions, body, ..
        }
        | Expr::Labels {
            definitions, body, ..
        } => {
            definitions
                .iter()
                .any(|definition| in_lambda(&definition.lambda))
                || any(body)
        }
        Expr::Progn(forms)
        | Expr::Locally { body: forms, .. }
        | Expr::Macrolet { body: forms, .. }
        | Expr::SymbolMacrolet { body: forms, .. }
        | Expr::Block { body: forms, .. }
        | Expr::EvalWhen { body: forms, .. } => any(forms),
        Expr::Let { bindings, body, .. } => {
            bindings
                .iter()
                .filter_map(|binding| binding.value.as_ref())
                .any(predicate)
                || any(body)
        }
        Expr::Setq(bindings) => bindings.iter().any(|(_, form)| predicate(form)),
        Expr::If {
            test,
            then,
            otherwise,
        } => predicate(test) || predicate(then) || otherwise.as_deref().is_some_and(predicate),
        Expr::Tagbody(items) => items.iter().any(|item| match item {
            TagbodyItem::Tag(_) => false,
            TagbodyItem::Form(form) => predicate(form),
        }),
        Expr::UnwindProtect { protected, cleanup } => predicate(protected) || any(cleanup),
        Expr::Catch { tag, body } => predicate(tag) || any(body),
        Expr::Progv {
            symbols,
            values,
            body,
        } => predicate(symbols) || predicate(values) || any(body),
        Expr::ReturnFrom { value, .. } => value.as_deref().is_some_and(predicate),
        Expr::Throw { tag, value } => predicate(tag) || predicate(value),
        Expr::MultipleValueCall {
            function,
            arguments,
        } => predicate(function) || any(arguments),
        Expr::MultipleValueProg1 { first, forms } => predicate(first) || any(forms),
        Expr::The { value: form, .. } | Expr::LoadTimeValue { form, .. } => predicate(form),
        Expr::Constant(_)
        | Expr::Variable(_)
        | Expr::Function(FunctionDesignator::Name(_))
        | Expr::Go { .. } => false,
    }
}
