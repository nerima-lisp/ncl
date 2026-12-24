//! Layout controls, which the printer's logical blocks carry out.

mod justification;
mod layout;
mod named;

use crate::FormatError;
use crate::dispatch::PrettyDirective;
use crate::executor::{ExecutionState, FormatOutput};
use crate::model::Directive;

pub fn execute(
    kind: PrettyDirective,
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    match kind {
        PrettyDirective::Underscore => layout::execute_underscore(directive, state, output),
        PrettyDirective::Indent => layout::execute_indent(directive, state, output),
        PrettyDirective::Tab => layout::execute_tab(directive, state, output),
        PrettyDirective::LogicalBlock => layout::execute_logical_block(directive, state, output),
        PrettyDirective::Justification => {
            justification::execute_justification(directive, state, output)
        }
        PrettyDirective::Slash => named::execute(directive, state, output),
    }
}
