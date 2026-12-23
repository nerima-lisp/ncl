//! Free-variable and assignment analysis, used to decide cell boxing.
//!
//! The frozen AST refers to a variable by name, not by binding identity, so this
//! analysis is name-based. It is exact for code without variable shadowing,
//! which is what the lowering tests exercise, and is documented as a known
//! limitation for shadowing-heavy input.

use std::collections::BTreeSet;

use crate::ast::{Expr, FunctionDesignator, LambdaExpr, Operator, TagbodyItem};
use crate::symbols::SymbolRef;

use super::v2::analysis::{body_has_nested_return, body_requires_escaping_go};

mod free;
mod parameter_init;
use self::free::add_parameter_binding;
pub(super) use self::free::free_names;

/// The assignments and captures a body performs.
#[derive(Clone, Debug, Default)]
pub(super) struct Analysis {
    assigned: BTreeSet<SymbolRef>,
    captured: BTreeSet<SymbolRef>,
    lambda_escape: bool,
    lambda_depth: usize,
    /// How many enclosing forms install a handler region.
    region_depth: usize,
    region_assigned: BTreeSet<SymbolRef>,
}

impl Analysis {
    /// Whether a binding of `name` must be boxed into a cell.
    ///
    /// A binding is boxed when it is assigned somewhere and captured by a
    /// lambda, because two closures must observe each other's writes through
    /// one shared cell. It is also boxed when it is assigned inside a handler
    /// region, because a nonlocal exit reaches code after the region without
    /// passing through the SSA definitions made inside it.
    pub(super) fn needs_cell(&self, name: &SymbolRef) -> bool {
        self.region_assigned.contains(name)
            || self.assigned.contains(name) && (self.captured.contains(name) || self.lambda_escape)
    }

    pub(super) fn assigned_names(&self) -> Vec<SymbolRef> {
        self.assigned.iter().cloned().collect()
    }
}

/// Analyze a body for assignments and captures.
pub(super) fn analyze(forms: &[Expr]) -> Analysis {
    let mut analysis = Analysis::default();
    let mut bound = Vec::new();
    for form in forms {
        scan(form, &mut bound, &mut analysis);
    }
    analysis
}

fn scan_lambda(lambda: &LambdaExpr, bound: &mut Vec<SymbolRef>, analysis: &mut Analysis) {
    for name in free_names(lambda).variables {
        if !bound.contains(&name) {
            analysis.captured.insert(name);
        }
    }
    let mark = bound.len();
    analysis.lambda_depth += 1;
    let list = &lambda.lambda_list;
    for name in &list.required {
        add_parameter_binding(name, bound);
    }
    for optional in &list.optional {
        if let Some(default) = &optional.default {
            scan(default, bound, analysis);
        }
        add_parameter_binding(&optional.name, bound);
        if let Some(supplied_p) = &optional.supplied_p {
            add_parameter_binding(supplied_p, bound);
        }
    }
    if let Some(rest) = &list.rest {
        add_parameter_binding(rest, bound);
    }
    for key in &list.keys {
        if let Some(default) = &key.default {
            scan(default, bound, analysis);
        }
        add_parameter_binding(&key.name, bound);
        if let Some(supplied_p) = &key.supplied_p {
            add_parameter_binding(supplied_p, bound);
        }
    }
    for aux in &list.aux {
        if let Some(default) = &aux.default {
            scan(default, bound, analysis);
        }
        add_parameter_binding(&aux.name, bound);
    }
    for form in &lambda.body {
        scan(form, bound, analysis);
    }
    bound.truncate(mark);
    analysis.lambda_depth -= 1;
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per frozen AST variant keeps the walk auditable"
)]
fn scan(expr: &Expr, bound: &mut Vec<SymbolRef>, analysis: &mut Analysis) {
    match expr {
        Expr::Constant(_) | Expr::Variable(_) => {}
        Expr::Go { .. } => {
            if analysis.lambda_depth > 0 {
                analysis.lambda_escape = true;
            }
        }
        Expr::Setq(pairs) => {
            for (name, value) in pairs {
                analysis.assigned.insert(name.clone());
                if analysis.region_depth > 0 {
                    analysis.region_assigned.insert(name.clone());
                }
                scan(value, bound, analysis);
            }
        }
        Expr::Lambda(lambda) => scan_lambda(lambda, bound, analysis),
        Expr::Call {
            operator,
            arguments,
        } => {
            if let Operator::Lambda(lambda) = operator {
                scan_lambda(lambda, bound, analysis);
            }
            for argument in arguments {
                scan(argument, bound, analysis);
            }
        }
        Expr::Function(designator) => {
            if let FunctionDesignator::Lambda(lambda) = designator {
                scan_lambda(lambda, bound, analysis);
            }
        }
        Expr::If {
            test,
            then,
            otherwise,
        } => {
            scan(test, bound, analysis);
            scan(then, bound, analysis);
            if let Some(otherwise) = otherwise {
                scan(otherwise, bound, analysis);
            }
        }
        Expr::Progn(forms)
        | Expr::EvalWhen { body: forms, .. }
        | Expr::Locally { body: forms, .. }
        | Expr::Macrolet { body: forms, .. }
        | Expr::SymbolMacrolet { body: forms, .. } => {
            for form in forms {
                scan(form, bound, analysis);
            }
        }
        Expr::Block { name, body } => {
            let region = usize::from(body_has_nested_return(body, name));
            analysis.region_depth += region;
            for form in body {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= region;
        }
        Expr::ReturnFrom { value, .. } => {
            if analysis.lambda_depth > 0 {
                analysis.lambda_escape = true;
            }
            if let Some(value) = value {
                scan(value, bound, analysis);
            }
        }
        Expr::Tagbody(items) => {
            let forms = || {
                items.iter().filter_map(|item| match item {
                    TagbodyItem::Form(form) => Some(form),
                    TagbodyItem::Tag(_) => None,
                })
            };
            let region = usize::from(items.iter().any(|item| match item {
                TagbodyItem::Tag(tag) => {
                    forms().any(|form| body_requires_escaping_go(std::slice::from_ref(form), tag))
                }
                TagbodyItem::Form(_) => false,
            }));
            analysis.region_depth += region;
            for form in forms() {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= region;
        }
        Expr::Catch { tag, body } => {
            scan(tag, bound, analysis);
            analysis.region_depth += 1;
            for form in body {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= 1;
        }
        Expr::Throw { tag, value } => {
            scan(tag, bound, analysis);
            scan(value, bound, analysis);
        }
        Expr::UnwindProtect { protected, cleanup } => {
            analysis.region_depth += 1;
            scan(protected, bound, analysis);
            for form in cleanup {
                scan(form, bound, analysis);
            }
            analysis.region_depth -= 1;
        }
        Expr::Let { bindings, body, .. } => {
            for binding in bindings {
                if let Some(value) = &binding.value {
                    scan(value, bound, analysis);
                }
            }
            let mark = bound.len();
            bound.extend(bindings.iter().map(|binding| binding.name.clone()));
            for form in body {
                scan(form, bound, analysis);
            }
            bound.truncate(mark);
        }
        Expr::Progv {
            symbols,
            values,
            body,
        } => {
            scan(symbols, bound, analysis);
            scan(values, bound, analysis);
            for form in body {
                scan(form, bound, analysis);
            }
        }
        Expr::MultipleValueCall {
            function,
            arguments,
        } => {
            scan(function, bound, analysis);
            for argument in arguments {
                scan(argument, bound, analysis);
            }
        }
        Expr::MultipleValueProg1 { first, forms } => {
            scan(first, bound, analysis);
            for form in forms {
                scan(form, bound, analysis);
            }
        }
        Expr::The { value, .. } | Expr::LoadTimeValue { form: value, .. } => {
            scan(value, bound, analysis);
        }
        Expr::Flet {
            definitions, body, ..
        }
        | Expr::Labels {
            definitions, body, ..
        } => {
            for definition in definitions {
                scan(
                    &Expr::Lambda(Box::new(definition.lambda.clone())),
                    bound,
                    analysis,
                );
            }
            for form in body {
                scan(form, bound, analysis);
            }
        }
    }
}
