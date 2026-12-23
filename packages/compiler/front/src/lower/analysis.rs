//! Non-local return analysis for IR v2 control lowering.

#[path = "analysis/go.rs"]
mod go;
#[path = "analysis/returns.rs"]
mod returns;
#[path = "analysis/unwind.rs"]
mod unwind;

use super::ExitName;
use crate::ast::{Expr, GoTag};
use crate::symbols::SymbolRef;

pub(in crate::lower) fn body_has_nested_return(forms: &[Expr], name: &SymbolRef) -> bool {
    forms.iter().any(|form| returns::nested_return(form, name))
        || (forms
            .iter()
            .any(|form| unwind::mentions_return_from(form, name))
            && forms.iter().any(unwind::has_unwind_protect))
}

pub(in crate::lower) fn body_requires_escaping_go(forms: &[Expr], name: &GoTag) -> bool {
    forms.iter().any(|form| go::nested_go(form, name))
        || forms
            .iter()
            .any(|form| unwind::go_exits_unwind_protect(form, name))
}

/// Whether a lambda must carry the hidden tag for a lexical exit. This is
/// intentionally conservative: carrying an unused tag is cheaper than
/// turning a valid closure exit into a stale symbol lookup.
fn mentions_exit(forms: &[Expr], name: &ExitName) -> bool {
    forms.iter().any(|form| match name {
        ExitName::Block(block) => unwind::mentions_return_from(form, block),
        ExitName::Tag(tag) => go::contains_go(form, tag),
    })
}

pub(super) fn lambda_mentions_exit(lambda: &crate::ast::LambdaExpr, name: &ExitName) -> bool {
    returns::lambda_forms(lambda).any(|form| mentions_exit(std::slice::from_ref(form), name))
}

#[cfg(test)]
#[path = "tests/go_analysis.rs"]
mod go_analysis;
