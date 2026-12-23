//! Which lexical names a form reads or writes without binding them.

use std::collections::BTreeSet;

use crate::ast::{Expr, FunctionDesignator, LambdaExpr, Operator, TagbodyItem};
use crate::lambda_list::{LambdaList, ParamName};
use crate::symbols::SymbolRef;

use super::parameter_init::collect_parameter_init_free;

/// Names free in a form, split by Common Lisp's two lexical namespaces.
#[derive(Clone, Debug, Default)]
pub(in crate::lower) struct FreeNames {
    pub(in crate::lower) variables: BTreeSet<SymbolRef>,
    pub(in crate::lower) functions: BTreeSet<SymbolRef>,
}

/// The variables a lambda binds in its own body.
fn lambda_bindings(list: &LambdaList) -> Vec<SymbolRef> {
    let mut names = Vec::new();
    let mut add = |name: &ParamName| {
        if let ParamName::Symbol(symbol) = name {
            names.push(symbol.clone());
        }
    };
    for name in &list.required {
        add(name);
    }
    for optional in &list.optional {
        add(&optional.name);
        if let Some(supplied) = &optional.supplied_p {
            add(supplied);
        }
    }
    if let Some(rest) = &list.rest {
        add(rest);
    }
    for key in &list.keys {
        add(&key.name);
        if let Some(supplied) = &key.supplied_p {
            add(supplied);
        }
    }
    for aux in &list.aux {
        add(&aux.name);
    }
    names
}

pub(super) fn add_parameter_binding(name: &ParamName, bound_variables: &mut Vec<SymbolRef>) {
    if let ParamName::Symbol(symbol) = name {
        bound_variables.push(symbol.clone());
    }
}

pub(in crate::lower) fn free_names(lambda: &LambdaExpr) -> FreeNames {
    let mut free = FreeNames::default();
    collect_parameter_init_free(lambda, &mut free);
    let mut bound_variables = lambda_bindings(&lambda.lambda_list);
    let bound_functions = Vec::new();
    for form in &lambda.body {
        collect_free(form, &mut bound_variables, &bound_functions, &mut free);
    }
    free
}

fn collect_lambda_free(
    lambda: &LambdaExpr,
    bound_variables: &[SymbolRef],
    bound_functions: &[SymbolRef],
    free: &mut FreeNames,
) {
    for name in free_names(lambda).variables {
        if !bound_variables.contains(&name) {
            free.variables.insert(name);
        }
    }
    for name in free_names(lambda).functions {
        if !bound_functions.contains(&name) {
            free.functions.insert(name);
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per frozen AST variant keeps the walk auditable"
)]
pub(super) fn collect_free(
    expr: &Expr,
    bound_variables: &mut Vec<SymbolRef>,
    bound_functions: &[SymbolRef],
    free: &mut FreeNames,
) {
    match expr {
        Expr::Constant(_) | Expr::Go { .. } => {}
        Expr::Variable(name) => {
            if !bound_variables.contains(name) {
                free.variables.insert(name.clone());
            }
        }
        Expr::Call {
            operator,
            arguments,
        } => {
            if let Operator::Lambda(lambda) = operator {
                collect_lambda_free(lambda, bound_variables, bound_functions, free);
            } else if let Operator::Name(name) = operator
                && !bound_functions.contains(name)
            {
                free.functions.insert(name.clone());
            }
            for argument in arguments {
                collect_free(argument, bound_variables, bound_functions, free);
            }
        }
        Expr::Function(designator) => match designator {
            FunctionDesignator::Name(name) if !bound_functions.contains(name) => {
                free.functions.insert(name.clone());
            }
            FunctionDesignator::Lambda(lambda) => {
                collect_lambda_free(lambda, bound_variables, bound_functions, free);
            }
            FunctionDesignator::Name(_) => {}
        },
        Expr::Lambda(lambda) => collect_lambda_free(lambda, bound_variables, bound_functions, free),
        Expr::If {
            test,
            then,
            otherwise,
        } => {
            collect_free(test, bound_variables, bound_functions, free);
            collect_free(then, bound_variables, bound_functions, free);
            if let Some(otherwise) = otherwise {
                collect_free(otherwise, bound_variables, bound_functions, free);
            }
        }
        Expr::Progn(forms)
        | Expr::EvalWhen { body: forms, .. }
        | Expr::Block { body: forms, .. }
        | Expr::Locally { body: forms, .. }
        | Expr::Macrolet { body: forms, .. }
        | Expr::SymbolMacrolet { body: forms, .. } => {
            for form in forms {
                collect_free(form, bound_variables, bound_functions, free);
            }
        }
        Expr::ReturnFrom { value, .. } => {
            if let Some(value) = value {
                collect_free(value, bound_variables, bound_functions, free);
            }
        }
        Expr::Tagbody(items) => {
            for item in items {
                if let TagbodyItem::Form(form) = item {
                    collect_free(form, bound_variables, bound_functions, free);
                }
            }
        }
        Expr::Catch { tag, body } => {
            collect_free(tag, bound_variables, bound_functions, free);
            for form in body {
                collect_free(form, bound_variables, bound_functions, free);
            }
        }
        Expr::Throw { tag, value } => {
            collect_free(tag, bound_variables, bound_functions, free);
            collect_free(value, bound_variables, bound_functions, free);
        }
        Expr::UnwindProtect { protected, cleanup } => {
            collect_free(protected, bound_variables, bound_functions, free);
            for form in cleanup {
                collect_free(form, bound_variables, bound_functions, free);
            }
        }
        Expr::Let { bindings, body, .. } => {
            for binding in bindings {
                if let Some(value) = &binding.value {
                    collect_free(value, bound_variables, bound_functions, free);
                }
            }
            let mark = bound_variables.len();
            bound_variables.extend(bindings.iter().map(|binding| binding.name.clone()));
            for form in body {
                collect_free(form, bound_variables, bound_functions, free);
            }
            bound_variables.truncate(mark);
        }
        Expr::Progv {
            symbols,
            values,
            body,
        } => {
            collect_free(symbols, bound_variables, bound_functions, free);
            collect_free(values, bound_variables, bound_functions, free);
            for form in body {
                collect_free(form, bound_variables, bound_functions, free);
            }
        }
        Expr::Setq(pairs) => {
            for (name, value) in pairs {
                if !bound_variables.contains(name) {
                    free.variables.insert(name.clone());
                }
                collect_free(value, bound_variables, bound_functions, free);
            }
        }
        Expr::MultipleValueCall {
            function,
            arguments,
        } => {
            collect_free(function, bound_variables, bound_functions, free);
            for argument in arguments {
                collect_free(argument, bound_variables, bound_functions, free);
            }
        }
        Expr::MultipleValueProg1 { first, forms } => {
            collect_free(first, bound_variables, bound_functions, free);
            for form in forms {
                collect_free(form, bound_variables, bound_functions, free);
            }
        }
        Expr::The { value, .. } | Expr::LoadTimeValue { form: value, .. } => {
            collect_free(value, bound_variables, bound_functions, free);
        }
        Expr::Flet {
            definitions, body, ..
        } => {
            for definition in definitions {
                collect_lambda_free(&definition.lambda, bound_variables, bound_functions, free);
            }
            let mut names = bound_functions.to_vec();
            names.extend(definitions.iter().map(|definition| definition.name.clone()));
            for form in body {
                collect_free(form, bound_variables, &names, free);
            }
        }
        Expr::Labels {
            definitions, body, ..
        } => {
            let mut names = bound_functions.to_vec();
            names.extend(definitions.iter().map(|definition| definition.name.clone()));
            for definition in definitions {
                collect_lambda_free(&definition.lambda, bound_variables, &names, free);
            }
            for form in body {
                collect_free(form, bound_variables, &names, free);
            }
        }
    }
}
