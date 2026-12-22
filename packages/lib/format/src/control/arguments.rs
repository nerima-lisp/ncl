use crate::executor::{ControlFrame, Flow, ResolvedParameter};
use crate::model::Directive;

use super::{FlowResult, State, integer_parameter, invalid_parameter, invalid_use};

pub(super) fn execute_star(directive: &Directive, state: &mut State<'_>) -> FlowResult {
    let parameters = state.parameters(directive)?;
    if parameters.len() > 1 || (directive.colon && directive.at_sign) {
        return Err(invalid_parameter(directive));
    }
    let default = i64::from(!directive.at_sign);
    let count = usize::try_from(integer_parameter(&parameters, 0, default, directive)?)
        .map_err(|_| invalid_parameter(directive))?;
    if directive.colon {
        if count > state.index {
            return Err(invalid_parameter(directive));
        }
        state.index -= count;
    } else if directive.at_sign {
        if count > state.arguments.len() {
            return Err(invalid_parameter(directive));
        }
        state.index = count;
    } else {
        state.index = state
            .index
            .checked_add(count)
            .filter(|index| *index <= state.arguments.len())
            .ok_or_else(|| invalid_parameter(directive))?;
    }
    Ok(Flow::Continue)
}

pub(super) fn execute_up_arrow(directive: &Directive, state: &mut State<'_>) -> FlowResult {
    let parameters = state.parameters(directive)?;
    if directive.at_sign {
        return Err(invalid_use(directive));
    }
    if parameters.len() > 3 {
        return Err(invalid_parameter(directive));
    }
    // An omitted or `v`-supplied NIL parameter counts as not given.
    let supplied: Vec<_> = parameters
        .into_iter()
        .filter(|parameter| *parameter != ResolvedParameter::Unsupplied)
        .collect();
    let scope = colon_up_arrow_scope(&state.frames);
    if directive.colon && scope.is_none() {
        return Err(invalid_use(directive));
    }
    let escape = match supplied.as_slice() {
        [] => match scope {
            Some(UpArrowScope::Iteration { last_sublist }) if directive.colon => last_sublist,
            Some(UpArrowScope::Iteration { .. } | UpArrowScope::Block) | None => {
                state.remaining() == 0
            }
        },
        [only] => *only == ResolvedParameter::Integer(0),
        [first, second] => first == second,
        [
            ResolvedParameter::Integer(first),
            ResolvedParameter::Integer(second),
            ResolvedParameter::Integer(third),
        ] => first <= second && second <= third,
        [..] => return Err(invalid_parameter(directive)),
    };
    Ok(match scope {
        _ if !escape => Flow::Continue,
        Some(UpArrowScope::Iteration { .. }) if directive.colon => Flow::EscapeIterations,
        Some(UpArrowScope::Iteration { .. } | UpArrowScope::Block) | None => Flow::Escape,
    })
}

#[derive(Clone, Copy)]
enum UpArrowScope {
    Iteration { last_sublist: bool },
    Block,
}

fn colon_up_arrow_scope(frames: &[ControlFrame]) -> Option<UpArrowScope> {
    let (index, frame) = frames.iter().enumerate().rev().find(|(_, frame)| {
        matches!(
            frame,
            ControlFrame::Iteration { .. }
                | ControlFrame::LogicalBlock
                | ControlFrame::Justification
        )
    })?;
    match frame {
        ControlFrame::Iteration {
            colon: true,
            last_sublist,
            ..
        } => Some(UpArrowScope::Iteration {
            last_sublist: *last_sublist,
        }),
        ControlFrame::Iteration { .. } => None,
        ControlFrame::LogicalBlock | ControlFrame::Justification => {
            let outer_frames = frames.get(..index)?;
            let outer_iteration = outer_frames
                .iter()
                .rev()
                .find(|frame| matches!(frame, ControlFrame::Iteration { .. }));
            match outer_iteration {
                Some(ControlFrame::Iteration { colon: true, .. }) => Some(UpArrowScope::Block),
                Some(
                    ControlFrame::Iteration { colon: false, .. }
                    | ControlFrame::LogicalBlock
                    | ControlFrame::Justification,
                )
                | None => None,
            }
        }
    }
}
