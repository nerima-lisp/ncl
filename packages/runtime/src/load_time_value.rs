use std::collections::HashSet;

use ncl_compiler_front::ast::{Expr, FunctionDesignator, LambdaExpr, Operator, TagbodyItem};
use ncl_compiler_front::{EvalSituation, LambdaList, Literal, ParamName};
use ncl_object::{HeapRootedWord, ThreadContext};

use crate::direct::SharedLiterals;
use crate::{Evaluation, RuntimeError};

fn unsupported() -> RuntimeError {
    RuntimeError::Native("unsupported expression while preparing load-time values".into())
}

fn literal_ids(
    literal: &Literal,
    ids: &mut HashSet<u32>,
    context: &ThreadContext,
) -> Result<(), RuntimeError> {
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
        _ => return Err(unsupported()),
    }
    Ok(())
}

fn visit_parameter(
    name: &mut ParamName,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    match name {
        ParamName::Symbol(_) => Ok(()),
        ParamName::Pattern(list) => visit_list(list, visit),
        _ => Err(unsupported()),
    }
}

fn visit_list(
    list: &mut LambdaList,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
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

fn visit_lambda(
    lambda: &mut LambdaExpr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    visit_list(&mut lambda.lambda_list, visit)?;
    visit_forms(&mut lambda.body, visit)
}

fn visit_forms(
    forms: &mut [Expr],
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    for form in forms {
        walk(form, visit)?;
    }
    Ok(())
}

fn visit_control(
    expr: &mut Expr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
    match expr {
        Expr::Catch { tag, body } => {
            walk(tag, visit)?;
            visit_forms(body, visit)?;
        }
        Expr::Throw { tag, value } => {
            walk(tag, visit)?;
            walk(value, visit)?;
        }
        Expr::UnwindProtect { protected, cleanup } => {
            walk(protected, visit)?;
            visit_forms(cleanup, visit)?;
        }
        Expr::Let { bindings, body, .. } => {
            for binding in bindings {
                if let Some(value) = &mut binding.value {
                    walk(value, visit)?;
                }
            }
            visit_forms(body, visit)?;
        }
        Expr::Progv {
            symbols,
            values,
            body,
        } => {
            walk(symbols, visit)?;
            walk(values, visit)?;
            visit_forms(body, visit)?;
        }
        _ => return Err(unsupported()),
    }
    Ok(())
}

fn walk(
    expr: &mut Expr,
    visit: &mut impl FnMut(&mut Expr, bool) -> Result<(), RuntimeError>,
) -> Result<(), RuntimeError> {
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
                _ => return Err(unsupported()),
            }
            visit_forms(arguments, visit)?;
        }
        Expr::Function(designator) => match designator {
            FunctionDesignator::Name(_) => {}
            FunctionDesignator::Lambda(lambda) => visit_lambda(lambda, visit)?,
            _ => return Err(unsupported()),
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
                    _ => return Err(unsupported()),
                }
            }
        }
        Expr::Catch { .. }
        | Expr::Throw { .. }
        | Expr::UnwindProtect { .. }
        | Expr::Let { .. }
        | Expr::Progv { .. } => visit_control(expr, visit)?,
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
        _ => return Err(unsupported()),
    }
    visit(expr, true)
}

impl Evaluation<'_> {
    pub(crate) fn prepare_load_time_values(
        &mut self,
        expr: &mut Expr,
        literals: &mut SharedLiterals,
    ) -> Result<(), RuntimeError> {
        let mut ids: HashSet<u32> = literals.literal_objects.keys().copied().collect();
        walk(expr, &mut |node, leaving| {
            self.context.check_control_stack()?;
            if !leaving && let Expr::Constant(literal) = node {
                literal_ids(literal, &mut ids, self.context)?;
            }
            Ok(())
        })?;
        let mut next = Some(u32::MAX);
        walk(expr, &mut |node, leaving| {
            self.context.check_control_stack()?;
            if leaving && let Expr::LoadTimeValue { form, .. } = node {
                let (value, _) = self.compile_expr(form, literals)?;
                let rooted = HeapRootedWord::new(self.context, value)?;
                let identity = loop {
                    let candidate = next.ok_or_else(unsupported)?;
                    next = candidate.checked_sub(1);
                    if ids.insert(candidate) {
                        break candidate;
                    }
                };
                literals.literal_objects.insert(identity, rooted);
                *node = Expr::Constant(Literal::Object { identity });
            }
            Ok(())
        })
    }
}
