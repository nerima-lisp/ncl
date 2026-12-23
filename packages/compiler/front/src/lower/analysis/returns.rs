use crate::ast::{Expr, FunctionDesignator, Operator};
use crate::symbols::SymbolRef;

use super::unwind::{any_subform, mentions_return_from};

pub(super) fn lambda_forms(lambda: &crate::ast::LambdaExpr) -> impl Iterator<Item = &Expr> {
    lambda
        .lambda_list
        .optional
        .iter()
        .filter_map(|parameter| parameter.default.as_ref())
        .chain(
            lambda
                .lambda_list
                .keys
                .iter()
                .filter_map(|parameter| parameter.default.as_ref()),
        )
        .chain(
            lambda
                .lambda_list
                .aux
                .iter()
                .filter_map(|parameter| parameter.default.as_ref()),
        )
        .chain(lambda.body.iter())
}

/// Whether `expr` contains a `(return-from name ...)` inside a nested function,
/// which forces the block onto the native non-local exit.
pub(super) fn nested_return(expr: &Expr, name: &SymbolRef) -> bool {
    let exits = |lambda: &crate::ast::LambdaExpr| {
        lambda_forms(lambda).any(|form| mentions_return_from(form, name))
    };
    let nested = |form: &Expr| nested_return(form, name);
    match expr {
        Expr::Lambda(lambda) | Expr::Function(FunctionDesignator::Lambda(lambda)) => exits(lambda),
        Expr::Call {
            operator: Operator::Lambda(lambda),
            arguments,
        } => exits(lambda) || arguments.iter().any(nested),
        Expr::Flet {
            definitions, body, ..
        }
        | Expr::Labels {
            definitions, body, ..
        } => {
            definitions
                .iter()
                .any(|definition| exits(&definition.lambda))
                || body.iter().any(nested)
        }
        other => any_subform(other, &nested),
    }
}

#[cfg(test)]
mod tests {
    use super::{mentions_return_from, nested_return};
    use crate::ast::{Expr, LambdaExpr, Operator};
    use crate::lambda_list::LambdaList;
    use crate::symbols::SymbolRef;

    fn return_from(name: &SymbolRef) -> Expr {
        Expr::ReturnFrom {
            name: name.clone(),
            value: None,
        }
    }

    fn lambda_returning(name: &SymbolRef) -> Expr {
        Expr::Lambda(Box::new(LambdaExpr {
            lambda_list: LambdaList::new(),
            declarations: Vec::new(),
            docstring: None,
            body: vec![return_from(name)],
        }))
    }

    #[test]
    fn multiple_value_call_return_analysis_scans_function_and_arguments() {
        let target = SymbolRef::interned("COMMON-LISP", "NIL");
        let function_return = Expr::MultipleValueCall {
            function: Box::new(lambda_returning(&target)),
            arguments: Vec::new(),
        };
        assert!(nested_return(&function_return, &target));

        let argument_return = Expr::MultipleValueCall {
            function: Box::new(Expr::Variable(SymbolRef::interned(
                "COMMON-LISP-USER",
                "FUNCTION",
            ))),
            arguments: vec![lambda_returning(&target)],
        };
        assert!(nested_return(&argument_return, &target));

        let direct_return_in_function = Expr::MultipleValueCall {
            function: Box::new(Expr::Call {
                operator: Operator::Name(SymbolRef::interned("COMMON-LISP-USER", "FUNCTION")),
                arguments: vec![return_from(&target)],
            }),
            arguments: Vec::new(),
        };
        assert!(mentions_return_from(&direct_return_in_function, &target));

        let direct_return_in_argument = Expr::MultipleValueCall {
            function: Box::new(Expr::Variable(SymbolRef::interned(
                "COMMON-LISP-USER",
                "FUNCTION",
            ))),
            arguments: vec![return_from(&target)],
        };
        assert!(mentions_return_from(&direct_return_in_argument, &target));
    }

    #[test]
    fn nested_return_analysis_scans_the_value_of_another_return() {
        let target = SymbolRef::interned("COMMON-LISP-USER", "B");
        let outer = Expr::ReturnFrom {
            name: SymbolRef::interned("COMMON-LISP-USER", "C"),
            value: Some(Box::new(lambda_returning(&target))),
        };
        assert!(nested_return(&outer, &target));
    }
}
