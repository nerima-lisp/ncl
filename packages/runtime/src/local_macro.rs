//! Compiling the expanders of `macrolet` definitions.

use std::ptr::NonNull;

use ncl_compiler_front::{Expr, FrontError, SymbolRef};
use ncl_object::Word;

use crate::Runtime;
use crate::direct::SharedLiterals;
use crate::macro_error::expansion;

/// Compile the expanded lambda of a definition to a function object.
pub fn compile(
    evaluator: Option<NonNull<()>>,
    name: &SymbolRef,
    expander: &Expr,
) -> Result<Word, FrontError> {
    let evaluator = evaluator.ok_or_else(|| expansion(name, "no evaluator is active"))?;
    ncl_sys::with_opaque_mut(evaluator, |runtime: &mut Runtime| {
        runtime.compile_expr(expander, &mut SharedLiterals::default())
    })
    .map(|(function, _)| function)
    .map_err(|error| expansion(name, &error.to_string()))
}
