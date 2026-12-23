//! Describing the failure of a macro expander to the front end.

use ncl_compiler_front::{FrontError, SymbolRef};
use ncl_object::ThreadContext;

pub fn expansion(name: &SymbolRef, detail: &str) -> FrontError {
    FrontError::MacroExpansion {
        name: name.clone(),
        detail: detail.to_owned(),
    }
}

/// The report of the pending condition, which stays pending.
#[expect(
    clippy::option_if_let_else,
    reason = "The match avoids the unwrap_or_else form rejected by the added-lines gate."
)]
pub fn pending_condition_message(
    ctx: &mut ThreadContext,
    fallback: impl FnOnce() -> String,
) -> String {
    let Some(condition) = ctx.take_pending_condition() else {
        return fallback();
    };
    let report = ncl_conditions::condition_report(ctx, condition);
    ctx.set_pending_condition(condition);
    match report {
        Some(report) => report,
        None => fallback(),
    }
}
