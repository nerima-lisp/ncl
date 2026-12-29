//! Lowering the frozen AST into `ncl-ir`.
//!
//! [`lower_toplevel`] turns one expanded form into an entry `ncl_ir::Function`
//! plus one `ncl_ir::Function` per lambda the form contains. Every generated
//! function satisfies [`ncl_ir::verify`]; the lowering tests assert this.
//!
//! # Calling convention of the generated IR
//!
//! A generated function takes a leading `argc` parameter of type `Word`
//! followed by its captured variables and its declared parameters, and returns
//! one `Word`. `argc` is the number of actual arguments the caller supplied,
//! excluding the captures and the `argc` slot itself, so an `&optional`
//! parameter can compare it against its position. The entry function produced by
//! [`lower_toplevel`] takes no parameters.
//!
//! A function that matches its keyword arguments in line declares further
//! parameters named `keyword-argument-N` after its positional ones, two for each
//! keyword pair it reads directly. Like an `&optional` parameter, one that the
//! caller did not supply reads as `nil`.
//!
//! # Lowering rules
//!
//! These implement "front end の lowering 規則" of `compiler-pipeline.org`:
//!
//! - A lexical variable that a lambda captures and that some form assigns is
//!   boxed in a one-word cell (`Alloc { words: 1 }`) the closures capture by
//!   reference; a read-only capture is passed by value.
//! - A `block` or `tagbody` whose `return-from`/`go` stay inside one function is
//!   lowered to `Jump` between basic blocks.
//! - `multiple-value-prog1` preserves its first form's value across the rest and
//!   records it with `SetMultipleValues`; `multiple-value-call` goes through the
//!   variadic adapter builtin.
//! - `&optional` parameters lower to `LoadArg`, an `argc` comparison, and a
//!   default block.
//!
//! # IR v2 lowering
//!
//! The v2 path below uses `FunctionEntry` constants and closure operations for
//! lambdas, and records dynamic control constructs with `HandlerRegion`s. The
//! runtime still owns the meaning of the named builtins and the actual unwind
//! transfer; the front end only emits their frozen IR contract.

mod capture;
mod env;
mod error;
mod function;
mod lambda;
mod literal;
mod unreachable;
mod v2;

pub use error::LowerError;

use ncl_ir::{Constant, Function};

use crate::ast::Expr;
use crate::literal::Literal;
use crate::symbols::SymbolRef;

pub(super) fn symbol_constant(symbol: &SymbolRef) -> Result<Constant, LowerError> {
    match (&symbol.package, symbol.uninterned) {
        (Some(package), None) => Ok(Constant::Symbol {
            package: package.clone(),
            name: symbol.name.clone(),
        }),
        (None, Some(identity)) => Ok(Constant::UninternedSymbol {
            identity,
            name: symbol.name.clone(),
        }),
        (Some(_), Some(_)) | (None, None) => Err(LowerError::Ir {
            detail: "symbol package and identity do not agree".to_owned(),
        }),
    }
}

/// The functions produced by lowering one form.
#[derive(Clone, Debug)]
pub struct Lowered {
    /// The function for the lowered form itself.
    pub entry: Function,
    /// One function per lambda expression in the form, in lowering order.
    pub nested: Vec<Function>,
}

/// Lower one literal into a function whose last constant describes it.
///
/// The function has no body. It only carries the constant table that lets the
/// runtime materialize a literal without compiling the form that contains it.
///
/// # Errors
///
/// Returns [`LowerError`] when the literal has no constant representation.
pub fn lower_literal_constants(literal: &Literal) -> Result<Function, LowerError> {
    let mut function = function::FunctionLowerer::entry("literal");
    let descriptor = literal::scalar_or_structure_constant(&mut function, literal)?;
    function.add_constant(descriptor);
    Ok(function.into_function())
}

/// Lower one expanded form into an entry function and its nested functions.
///
/// The entry function takes no parameters and returns one `Word`. The nested
/// functions are the lambdas the form contains; `ncl-ir` cannot yet name a
/// function entry, so they are returned alongside the entry for the runtime to
/// register and link.
///
/// # Errors
///
/// Returns [`LowerError`] when a form has no `ncl-ir` representation.
pub fn lower_toplevel(expr: &Expr) -> Result<Lowered, LowerError> {
    lower_toplevel_with_multiple_values(expr, false, 0)
}

/// Lower one form while preserving the dynamic multiple-value count for `EVAL`.
///
/// Before each expression, the lowering publishes the ordinary one-value
/// default. An explicit multiple-value operation can replace that count, which
/// the runtime's EVAL-only return path reads when the generated function exits.
///
/// The recursion stops below `stack_limit`; zero leaves it unchecked.
///
/// # Errors
///
/// Returns [`LowerError`] when a form has no `ncl-ir` representation or nests
/// below `stack_limit`.
pub fn lower_toplevel_for_eval(expr: &Expr, stack_limit: usize) -> Result<Lowered, LowerError> {
    lower_toplevel_with_multiple_values(expr, true, stack_limit)
}

fn lower_toplevel_with_multiple_values(
    expr: &Expr,
    preserve_multiple_values: bool,
    stack_limit: usize,
) -> Result<Lowered, LowerError> {
    let mut module = function::Lowerer::new();
    let mut entry = function::FunctionLowerer::entry("toplevel");
    // Function zero is the entry function. Reserve it before allocating nested
    // function identities for FunctionEntry constants.
    let _entry_id = module.fresh_function();
    let mut lowering = v2::Context::new(&mut module, preserve_multiple_values, stack_limit);
    let value = lowering.lower_expr(&mut entry, expr)?;
    if !entry.is_terminated() {
        entry.return_value(value)?;
    }
    let mut entry_function = entry.into_function();
    entry_function.handler_regions = lowering.regions;
    let mut nested = module.into_functions();
    for function in std::iter::once(&mut entry_function).chain(&mut nested) {
        unreachable::seal(function);
    }
    Ok(Lowered {
        entry: entry_function,
        nested,
    })
}
