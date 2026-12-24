use ncl_object::Word;
use ncl_printer::{LayoutEvent, LayoutText, NewlineKind, PrintOptions, TabKind, layout_limits};

use crate::control::{list_elements, with_rooted_words};
use crate::executor::{
    ControlFrame, ExecutionState, FormatOutput, ResolvedParameter, execute_control,
};
use crate::model::{
    ControlPart, ControlSegment, Directive, DirectiveBody, FormatControl, TerminatorKind,
};
use crate::{FormatError, FormatErrorKind};

fn pretty(state: &mut ExecutionState<'_>) -> bool {
    PrintOptions::from_specials(state.ctx, state.runtime).pretty()
}

pub(super) fn execute_underscore(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    if !directive.parameters.is_empty() {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    if output.recording.is_none() || !pretty(state) {
        return Ok(());
    }
    let kind = match (directive.colon, directive.at_sign) {
        (false, false) => NewlineKind::Linear,
        (true, false) => NewlineKind::Fill,
        (false, true) => NewlineKind::Miser,
        (true, true) => {
            output.column = 0;
            output.line_start = true;
            NewlineKind::Mandatory
        }
    };
    output.record(LayoutEvent::Newline(kind));
    Ok(())
}

pub(super) fn execute_indent(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    if directive.at_sign || directive.parameters.len() > 1 {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    let amount = match state.parameters(directive)?.first() {
        None | Some(ResolvedParameter::Unsupplied) => 0,
        Some(ResolvedParameter::Integer(value)) => *value,
        Some(_) => {
            return Err(FormatError::at(
                directive,
                FormatErrorKind::InvalidParameter,
            ));
        }
    };
    if pretty(state) {
        output.record(LayoutEvent::Indent {
            current: directive.colon,
            amount,
        });
    }
    Ok(())
}

pub(super) fn execute_tab(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    if directive.parameters.len() > 2 {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    let parameters = state.parameters(directive)?;
    let column = output.column;
    let column_number = parameter_usize(&parameters, 0, 1, directive)?;
    let column_increment = parameter_usize(&parameters, 1, 1, directive)?;
    let spaces = if directive.at_sign {
        relative_tab_spaces(column, column_number, column_increment, directive)?
    } else {
        absolute_tab_spaces(column, column_number, column_increment, directive)?
    };
    if directive.colon && (output.recording.is_none() || !pretty(state)) {
        return Ok(());
    }
    if output.recording.is_some() {
        output.record(LayoutEvent::Tab {
            kind: match (directive.colon, directive.at_sign) {
                (false, false) => TabKind::Line,
                (true, false) => TabKind::Section,
                (false, true) => TabKind::LineRelative,
                (true, true) => TabKind::SectionRelative,
            },
            column: column_number,
            increment: column_increment,
        });
        output.column = column.saturating_add(spaces);
        output.line_start &= spaces == 0;
        return Ok(());
    }
    for _ in 0..spaces {
        output.write_char(' ')?;
    }
    Ok(())
}

fn absolute_tab_spaces(
    column: usize,
    target: usize,
    increment: usize,
    directive: &Directive,
) -> Result<usize, FormatError> {
    if column < target {
        return Ok(target - column);
    }
    if increment == 0 {
        return Ok(0);
    }
    let steps = column
        .checked_sub(target)
        .and_then(|distance| distance.checked_div(increment))
        .and_then(|steps| steps.checked_add(1))
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    let next = target
        .checked_add(
            steps
                .checked_mul(increment)
                .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?,
        )
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    next.checked_sub(column)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))
}

fn relative_tab_spaces(
    column: usize,
    distance: usize,
    increment: usize,
    directive: &Directive,
) -> Result<usize, FormatError> {
    let target = column
        .checked_add(distance)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    if increment == 0 {
        return Ok(distance);
    }
    let remainder = target % increment;
    let alignment = if remainder == 0 {
        0
    } else {
        increment - remainder
    };
    distance
        .checked_add(alignment)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))
}

pub(super) fn parameter_usize(
    parameters: &[ResolvedParameter],
    index: usize,
    default: usize,
    directive: &Directive,
) -> Result<usize, FormatError> {
    match parameters.get(index) {
        None | Some(ResolvedParameter::Unsupplied) => Ok(default),
        Some(ResolvedParameter::Integer(value)) if *value >= 0 => usize::try_from(*value)
            .map_err(|_| FormatError::at(directive, FormatErrorKind::InvalidParameter)),
        Some(_) => Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidParameter,
        )),
    }
}

pub(super) fn execute_logical_block(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    if !directive.parameters.is_empty()
        || !matches!(
            directive.terminator,
            Some(terminator)
                if terminator.kind == TerminatorKind::GreaterThan && terminator.colon
        )
    {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    let DirectiveBody::Clauses(segments) = &directive.body else {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    };
    let (prefix, per_line, body, suffix) = logical_block_parts(segments, directive)?;
    let fill = directive
        .terminator
        .is_some_and(|terminator| terminator.at_sign)
        && pretty(state);
    let list = if directive.at_sign {
        None
    } else {
        let list = state.take_argument(directive)?;
        if list != Word::NIL && !list.is_cons() {
            let options = PrintOptions::from_specials(state.ctx, state.runtime);
            return output.print(state, list, &options, directive);
        }
        Some(list)
    };
    let block = LogicalBlock {
        prefix,
        per_line,
        body,
        suffix,
        fill,
    };
    if output.recording.is_some() {
        return write_block(directive, state, list, &block, output);
    }
    let (column, line_start) = (output.column, output.line_start);
    output.recording = Some(LayoutText::new());
    let result = write_block(directive, state, list, &block, output);
    let recorded = output.recording.take().unwrap_or_default();
    output.column = column;
    output.line_start = line_start;
    result?;
    let limits = layout_limits(state.ctx, state.runtime);
    output.write_str(&recorded.lay_out(limits, column))
}

struct LogicalBlock<'a> {
    prefix: String,
    /// Every line of the block starts with the prefix.
    per_line: bool,
    body: &'a FormatControl,
    suffix: String,
    fill: bool,
}

/// Record a logical block over `list`, or over the remaining arguments.
fn write_block(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    list: Option<Word>,
    block: &LogicalBlock<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    output.record(LayoutEvent::Open {
        prefix: block.prefix.chars().count(),
        per_line: block.per_line.then(|| block.prefix.clone()),
    });
    output.write_str(&block.prefix)?;
    let fill = std::mem::replace(&mut output.fill, block.fill);
    let result = match list {
        Some(list) => execute_list_block(directive, state, list, block.body, output),
        None => execute_rest_block(directive, state, block.body, output),
    };
    output.fill = fill;
    result?;
    output.write_str(&block.suffix)?;
    output.record(LayoutEvent::Close);
    Ok(())
}

fn logical_block_parts<'a>(
    segments: &'a [ControlSegment],
    directive: &Directive,
) -> Result<(String, bool, &'a FormatControl, String), FormatError> {
    match segments {
        [body] => Ok((
            if directive.colon { "(" } else { "" }.to_owned(),
            false,
            &body.control,
            if directive.colon { ")" } else { "" }.to_owned(),
        )),
        [prefix, body] => {
            let prefix = literal_control(&prefix.control, directive)?;
            let per_line = body
                .separator
                .as_ref()
                .is_some_and(|separator| separator.at_sign);
            Ok((
                prefix,
                per_line,
                &body.control,
                if directive.colon {
                    ")".into()
                } else {
                    String::new()
                },
            ))
        }
        [prefix, body, suffix] => {
            let prefix = literal_control(&prefix.control, directive)?;
            let per_line = body
                .separator
                .as_ref()
                .is_some_and(|separator| separator.at_sign);
            Ok((
                prefix,
                per_line,
                &body.control,
                literal_control(&suffix.control, directive)?,
            ))
        }
        [] | [_, _, _, ..] => Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        )),
    }
}

fn literal_control(control: &FormatControl, directive: &Directive) -> Result<String, FormatError> {
    let mut text = String::new();
    for part in &control.parts {
        match part {
            ControlPart::Literal(literal) => text.push_str(literal),
            ControlPart::Directive(_) => {
                return Err(FormatError::at(
                    directive,
                    FormatErrorKind::InvalidDirectiveUse,
                ));
            }
        }
    }
    Ok(text)
}

fn execute_rest_block(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    body: &FormatControl,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    let arguments = state
        .arguments
        .get(state.index..)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))?;
    let mut frames = state.frames.clone();
    frames.push(ControlFrame::LogicalBlock);
    let mut nested = ExecutionState {
        arguments,
        index: 0,
        frames,
        ctx: state.ctx,
        runtime: state.runtime,
    };
    let _ = execute_control(&mut nested, body, output)?;
    state.index = state.arguments.len();
    Ok(())
}

fn execute_list_block(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    list: Word,
    body: &FormatControl,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    let elements = list_elements(state.ctx, list, directive)?;
    let runtime = state.runtime;
    let mut frames = state.frames.clone();
    frames.push(ControlFrame::LogicalBlock);
    with_rooted_words(state.ctx, &elements, directive, |ctx, rooted| {
        let mut nested = ExecutionState {
            arguments: rooted,
            index: 0,
            frames,
            ctx,
            runtime,
        };
        execute_control(&mut nested, body, output).map(drop)
    })
}
