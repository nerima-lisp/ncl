//! Compiling the expanders of `macrolet` definitions.

use ncl_compiler_front::{Expr, FrontError, SymbolRef};
use ncl_object::{ThreadContext, Word};

use crate::direct::SharedLiterals;
use crate::macro_error::expansion;
use crate::{Evaluation, evaluator::EvaluatorAccess};

/// Compile the expanded lambda of a definition to a function object.
pub fn compile(
    context: &mut ThreadContext,
    name: &SymbolRef,
    expander: &Expr,
) -> Result<Word, FrontError> {
    let access = context
        .evaluator_access::<EvaluatorAccess>()
        .ok_or_else(|| expansion(name, "no evaluator is active"))?;
    let mut evaluation = Evaluation {
        context,
        access: &access,
    };
    evaluation
        .compile_expr(expander, &mut SharedLiterals::default())
        .map(|(function, _)| function)
        .map_err(|error| expansion(name, &error.to_string()))
}
