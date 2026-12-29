//! Macroexpansion, declarations, compiler macros, and IR lowering.
//!
//! `ncl-compiler-front` turns reader output (`ncl-object` values) into the
//! internal AST in [`ast`], tracks lexical and declaration environments, expands
//! macros through [`MacroCaller`], and lowers the AST into `ncl-ir` in [`lower`].
//!
//! # Frozen contract
//!
//! [`ast`], [`literal`], [`symbols`], [`types`], [`lambda_list`], and
//! [`declaration`] are the frozen boundary that the lowering lane consumes.
//! Adding a field or a variant to any of them is a contract change.
//! [`MacroCaller`] and [`MacroRegistry`] are the other frozen entry points.
//!
//! # Lane scope
//!
//! The front-half lane owns `env`, `expand`, `special`, the declaration and
//! lambda-list parsers, [`MacroCaller`], and [`MacroRegistry`]. The back-half
//! lane owns [`lower`] (AST to `ncl-ir`) and the `function`/`class` symbol
//! registrations.

pub mod ast;
pub mod compiler_macro;
pub mod declaration;
pub mod env;
pub mod error;
pub mod expand;
pub mod form;
pub mod hir_builder;
pub mod lambda_list;
pub mod literal;
pub mod lower;
pub mod macro_caller;
pub mod register;
pub mod special;
pub mod symbols;
pub mod types;
pub mod visit;

pub mod owned_symbols;

pub use ast::{
    EvalSituation, Expr, FunctionDesignator, GoTag, LambdaExpr, LetBinding, LocalFunction,
    LocalMacro, Operator, SymbolMacro, TagbodyItem,
};
pub use compiler_macro::{ArityPattern, CompilerMacro, MacroExpander, MacroRegistry};
pub use declaration::{Declaration, OptimizeQuality, Quality, parse_declare_form};
pub use env::{LexicalEnv, MacroBinding, VariableBinding};
pub use error::FrontError;
pub use expand::{Body, FormExpander, LambdaListKind};
pub use lambda_list::{AuxParam, KeyParam, LambdaList, OptionalParam, ParamName};
pub use literal::{ListLiteral, Literal, NumberLiteral};
pub use lower::{
    LowerError, Lowered, lower_literal_constants, lower_toplevel, lower_toplevel_for_eval,
};
pub use macro_caller::MacroCaller;
pub use register::{owned_symbol_count, register};
pub use special::SpecialForm;
pub use symbols::SymbolRef;
pub use types::TypeSpecifier;
