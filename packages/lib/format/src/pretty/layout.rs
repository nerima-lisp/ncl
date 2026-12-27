use std::collections::HashSet;

use ncl_object::{ThreadContext, Word, car, cdr};
use ncl_printer::{
    CircleLabel, CircleScope, LayoutEvent, LayoutText, NewlineKind, PrintOptions, TabKind,
    has_circle_label, layout_limits,
};

use crate::control::{list_elements, object_error, with_rooted_words};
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
    output.write_repeated(' ', spaces)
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
    let mut scope = None;
    let list = if directive.at_sign {
        None
    } else {
        let list = state.take_argument(directive)?;
        if list != Word::NIL && !list.is_cons() {
            let options = PrintOptions::from_specials(state.ctx, state.runtime);
            return output.print(state, list, &options, directive);
        }
        let every_element = PrintOptions::from_specials(state.ctx, state.runtime).with_length(None);
        let (entered, label) = CircleScope::enter(state.ctx, state.runtime, list, &every_element)
            .map_err(|error| object_error(directive, error))?;
        match label {
            Some(CircleLabel::Reference(label)) => return output.write_str(&format!("#{label}#")),
            Some(CircleLabel::Definition(label)) => output.write_str(&format!("#{label}="))?,
            None => {}
        }
        scope = Some(entered);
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
        let result = write_block(directive, state, list, &block, output);
        drop(scope);
        return result;
    }
    let (column, line_start, written) = (output.column, output.line_start, output.written);
    output.recording = Some(LayoutText::new());
    let result = write_block(directive, state, list, &block, output);
    drop(scope);
    let recorded = output.recording.take().unwrap_or_default();
    output.column = column;
    output.line_start = line_start;
    // The recorded characters are counted again when the laid out text is written.
    output.written = written;
    result?;
    let limits = layout_limits(state.ctx, state.runtime);
    let text = recorded
        .lay_out_within(limits, column, output.room())
        .map_err(|error| object_error(directive, error))?;
    output.write_str(&text)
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
        labelled_tail: state.labelled_tail,
        frames,
        ctx: state.ctx,
        runtime: state.runtime,
    };
    execute_block_body(directive, &mut nested, body, output)?;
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
    let circle = PrintOptions::from_specials(state.ctx, state.runtime).circle();
    let (elements, labelled_tail) = block_elements(state.ctx, list, circle, directive)?;
    let runtime = state.runtime;
    let mut frames = state.frames.clone();
    frames.push(ControlFrame::LogicalBlock);
    with_rooted_words(state.ctx, &elements, directive, |ctx, rooted| {
        let mut nested = ExecutionState {
            arguments: rooted,
            index: 0,
            labelled_tail,
            frames,
            ctx,
            runtime,
        };
        execute_block_body(directive, &mut nested, body, output)
    })
}

/// Run the body of a logical block until it ends or needs the labelled rest of
/// the block's list, which it then prints after a dot.
fn execute_block_body(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    body: &FormatControl,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    match execute_control(state, body, output) {
        Err(error) if error.kind == FormatErrorKind::LabelledTail => {
            output.write_str(". ")?;
            let tail = state.arguments.last().copied().unwrap_or(Word::NIL);
            let options = PrintOptions::from_specials(state.ctx, state.runtime);
            output.print(state, tail, &options, directive)
        }
        result => result.map(drop),
    }
}

/// The elements of a logical block's list. When a later part of the list has a
/// `*print-circle*` label, that part is the last element and the flag is true.
fn block_elements(
    ctx: &ThreadContext,
    list: Word,
    circle: bool,
    directive: &Directive,
) -> Result<(Vec<Word>, bool), FormatError> {
    let mut elements = Vec::new();
    let mut seen = HashSet::new();
    let mut rest = list;
    while circle && rest.is_cons() {
        if !elements.is_empty() && has_circle_label(ctx, rest) {
            elements.push(rest);
            return Ok((elements, true));
        }
        if !seen.insert(rest) {
            break;
        }
        elements.push(car(ctx, rest).map_err(|error| object_error(directive, error))?);
        rest = cdr(ctx, rest).map_err(|error| object_error(directive, error))?;
    }
    list_elements(ctx, list, directive).map(|elements| (elements, false))
}
