//! Exhaustive traversal of expanded expressions and literal identities.

use std::collections::HashSet;
use std::hash::BuildHasher;

use crate::ast::{Expr, FunctionDesignator, LambdaExpr, Operator, TagbodyItem};
use crate::{EvalSituation, LambdaList, Literal, ParamName};
use ncl_object::{ObjectError, ThreadContext};

/// Collects the identities of shared literal objects.
///
/// # Errors
/// Returns an error when the control stack limit is reached.
pub fn literal_ids<E: From<ObjectError>, S: BuildHasher>(
    literal: &Literal,
    ids: &mut HashSet<u32, S>,
    context: &ThreadContext,
) -> Result<(), E> {
    context.check_control_stack()?;
    match literal {
        Literal::Object { identity }
        | Literal::SharedString { identity, .. }
        | Literal::SharedPathname { identity, .. } => {
            ids.insert(*identity);
        }
        Literal::Array {
            identity, elements, ..
        }
        | Literal::SpecializedArray {
            identity, elements, ..
        } => {
            ids.insert(*identity);
            for item in elements {
                literal_ids(item, ids, context)?;
            }
        }
        Literal::Vector(elements) => {
            for item in elements {
                literal_ids(item, ids, context)?;
            }
        }
        Literal::List(list) => {
            for item in list.parts() {
                literal_ids(item, ids, context)?;
            }
        }
        Literal::Nil
        | Literal::T
        | Literal::Symbol(_)
        | Literal::Package(_)
        | Literal::GlobalFunction(_)
        | Literal::Number(_)
        | Literal::Character(_)
        | Literal::String(_)
        | Literal::Pathname(_) => {}
    }
    Ok(())
}

fn visit_parameter<E>(
    name: &mut ParamName,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    match name {
        ParamName::Symbol(_) => Ok(()),
        ParamName::Pattern(list) => visit_list(list, visit),
    }
}

fn visit_list<E>(
    list: &mut LambdaList,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    for name in &mut list.required {
        visit_parameter(name, visit)?;
    }
    for item in &mut list.optional {
        visit_parameter(&mut item.name, visit)?;
        if let Some(value) = &mut item.default {
            walk(value, visit)?;
        }
        if let Some(name) = &mut item.supplied_p {
            visit_parameter(name, visit)?;
        }
    }
    if let Some(name) = &mut list.rest {
        visit_parameter(name, visit)?;
    }
    for item in &mut list.keys {
        visit_parameter(&mut item.name, visit)?;
        if let Some(value) = &mut item.default {
            walk(value, visit)?;
        }
        if let Some(name) = &mut item.supplied_p {
            visit_parameter(name, visit)?;
        }
    }
    for item in &mut list.aux {
        visit_parameter(&mut item.name, visit)?;
        if let Some(value) = &mut item.default {
            walk(value, visit)?;
        }
    }
    if let Some(name) = &mut list.body {
        visit_parameter(name, visit)?;
    }
    Ok(())
}

fn visit_lambda<E>(
    lambda: &mut LambdaExpr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    visit_list(&mut lambda.lambda_list, visit)?;
    visit_forms(&mut lambda.body, visit)
}

fn visit_forms<E>(
    forms: &mut [Expr],
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    for form in forms {
        walk(form, visit)?;
    }
    Ok(())
}

fn visit_pair<E>(
    first: &mut Expr,
    second: &mut Expr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    walk(first, visit)?;
    walk(second, visit)
}

fn visit_head_body<E>(
    head: &mut Expr,
    body: &mut [Expr],
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    walk(head, visit)?;
    visit_forms(body, visit)
}

fn visit_bindings<E>(
    bindings: &mut [crate::ast::LetBinding],
    body: &mut [Expr],
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    for binding in bindings {
        if let Some(value) = &mut binding.value {
            walk(value, visit)?;
        }
    }
    visit_forms(body, visit)
}

/// Visits an expanded expression before and after each node's children.
///
/// # Errors
/// Returns the first error produced by the visitor.
pub fn walk<E>(
    expr: &mut Expr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), E>,
) -> Result<(), E> {
    visit(expr, false)?;
    match expr {
        Expr::Constant(_) | Expr::Variable(_) | Expr::Go { .. } => {}
        Expr::Call {
            operator,
            arguments,
        } => {
            match operator {
                Operator::Name(_) | Operator::GlobalName(_) => {}
                Operator::Lambda(lambda) => visit_lambda(lambda, visit)?,
            }
            visit_forms(arguments, visit)?;
        }
        Expr::Function(designator) => match designator {
            FunctionDesignator::Name(_) => {}
            FunctionDesignator::Lambda(lambda) => visit_lambda(lambda, visit)?,
        },
        Expr::Lambda(lambda) => visit_lambda(lambda, visit)?,
        Expr::If {
            test,
            then,
            otherwise,
        } => {
            walk(test, visit)?;
            walk(then, visit)?;
            if let Some(value) = otherwise {
                walk(value, visit)?;
            }
        }
        Expr::Progn(body)
        | Expr::Block { body, .. }
        | Expr::Locally { body, .. }
        | Expr::Macrolet { body, .. }
        | Expr::SymbolMacrolet { body, .. } => visit_forms(body, visit)?,
        Expr::EvalWhen { situations, body } => {
            if situations
                .iter()
                .any(|situation| matches!(situation, EvalSituation::Execute | EvalSituation::Eval))
            {
                visit_forms(body, visit)?;
            }
        }
        Expr::ReturnFrom { value, .. } => {
            if let Some(value) = value {
                walk(value, visit)?;
            }
        }
        Expr::Tagbody(items) => {
            for item in items {
                match item {
                    TagbodyItem::Tag(_) => {}
                    TagbodyItem::Form(form) => walk(form, visit)?,
                }
            }
        }
        Expr::Catch { tag, body } => visit_head_body(tag, body, visit)?,
        Expr::Throw { tag, value } => visit_pair(tag, value, visit)?,
        Expr::UnwindProtect { protected, cleanup } => visit_head_body(protected, cleanup, visit)?,
        Expr::Let { bindings, body, .. } => visit_bindings(bindings, body, visit)?,
        Expr::Progv {
            symbols,
            values,
            body,
        } => {
            visit_pair(symbols, values, visit)?;
            visit_forms(body, visit)?;
        }
        Expr::Setq(pairs) => {
            for (_, value) in pairs {
                walk(value, visit)?;
            }
        }
        Expr::MultipleValueCall {
            function,
            arguments,
        } => {
            walk(function, visit)?;
            visit_forms(arguments, visit)?;
        }
        Expr::MultipleValueProg1 { first, forms } => {
            walk(first, visit)?;
            visit_forms(forms, visit)?;
        }
        Expr::The { value, .. } | Expr::LoadTimeValue { form: value, .. } => walk(value, visit)?,
        Expr::Flet {
            definitions, body, ..
        }
        | Expr::Labels {
            definitions, body, ..
        } => {
            for definition in definitions {
                visit_lambda(&mut definition.lambda, visit)?;
            }
            visit_forms(body, visit)?;
        }
    }
    visit(expr, true)
}
