use ncl_object::SizeLimit;
use ncl_printer::{PrintError, StringSink};

use crate::executor::{
    ControlFrame, ExecutionState, Flow, FormatOutput, ResolvedParameter, execute_control,
};
use crate::model::{
    ControlSegment, Directive, DirectiveBody, DirectiveKind, DirectiveModifiers, FormatControl,
};
use crate::{FormatError, FormatErrorKind};

use super::layout::parameter_usize;

// CLHS 22.3.6.2 uses 72 when the destination line width is unknown.
const UNKNOWN_LINE_WIDTH: usize = 72;

#[derive(Clone, Copy)]
struct JustificationParameters {
    special_prefix: bool,
    mincol: usize,
    colinc: usize,
    minpad: usize,
    padchar: char,
}

pub(super) fn execute_justification(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    let DirectiveBody::Clauses(segments) = &directive.body else {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    };
    if segments.is_empty() || directive.layout_conflict {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    let parameters = state.parameters(directive)?;
    if parameters.len() > 4 {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidParameter,
        ));
    }
    let mincol = parameter_usize(&parameters, 0, 0, directive)?;
    let colinc = parameter_usize(&parameters, 1, 1, directive)?;
    let minpad = parameter_usize(&parameters, 2, 0, directive)?;
    let padchar = match parameters.get(3) {
        None | Some(ResolvedParameter::Unsupplied) => ' ',
        Some(ResolvedParameter::Character(character)) => *character,
        Some(ResolvedParameter::Integer(_)) => {
            return Err(FormatError::at(
                directive,
                FormatErrorKind::InvalidParameter,
            ));
        }
    };
    validate_separators(segments, directive)?;
    let special_prefix = segments
        .first()
        .zip(
            segments
                .get(1)
                .and_then(|segment| segment.separator.as_ref())
                .filter(|separator| separator.colon),
        )
        .is_some();
    let saved_frames = state.frames.clone();
    state.frames.push(ControlFrame::Justification);
    let result = render_justified(
        directive,
        state,
        output,
        segments,
        JustificationParameters {
            special_prefix,
            mincol,
            colinc,
            minpad,
            padchar,
        },
    );
    state.frames = saved_frames;
    result
}

fn validate_separators(
    segments: &[ControlSegment],
    directive: &Directive,
) -> Result<(), FormatError> {
    for (index, segment) in segments.iter().enumerate().skip(1) {
        let Some(separator) = &segment.separator else {
            continue;
        };
        let prefix_separator = index == 1 && separator.colon;
        if separator.at_sign
            || (!prefix_separator && separator.colon)
            || (!prefix_separator && !separator.parameters.is_empty())
            || (prefix_separator && separator.parameters.len() > 2)
        {
            return Err(FormatError::at(
                directive,
                FormatErrorKind::InvalidDirectiveUse,
            ));
        }
    }
    Ok(())
}

fn render_justified(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
    segments: &[ControlSegment],
    parameters: JustificationParameters,
) -> Result<(), FormatError> {
    let JustificationParameters {
        special_prefix,
        mincol,
        colinc,
        minpad,
        padchar,
    } = parameters;
    let first = usize::from(special_prefix);
    let mut prefix = String::new();
    let mut line_width = UNKNOWN_LINE_WIDTH;
    let mut spare = 0;
    let mut prefix_escaped = false;
    // The clauses are all held until the field is built, so they share the room.
    let mut room = output.room();
    let prefix_control = segments.first().zip(
        segments
            .get(1)
            .and_then(|segment| segment.separator.as_ref())
            .filter(|separator| separator.colon),
    );
    if let Some((segment, separator)) = prefix_control {
        let (rendered_prefix, flow) = render_segment(state, &segment.control, room)?;
        room = room.less(rendered_prefix.len());
        prefix = rendered_prefix;
        prefix_escaped = flow != Flow::Continue;
        if !prefix_escaped {
            let (minimum_spare, requested_width) =
                separator_parameters(state, separator, directive)?;
            spare = minimum_spare;
            line_width = requested_width.unwrap_or(UNKNOWN_LINE_WIDTH);
        }
    }
    // CLHS 22.3.6.2: the clause `~^` leaves, and every clause after it, is discarded.
    let mut pieces = Vec::new();
    if !prefix_escaped {
        for segment in segments.iter().skip(first) {
            let (rendered, flow) = render_segment(state, &segment.control, room)?;
            if flow != Flow::Continue {
                break;
            }
            room = room.less(rendered.len());
            pieces.push(rendered);
        }
    }
    let field = justify(&pieces, mincol, colinc, minpad, padchar, room, directive)?;
    if special_prefix
        && !prefix_escaped
        && output
            .column
            .checked_add(spare)
            .and_then(|width| width.checked_add(display_width(&field)))
            .is_none_or(|width| width > line_width)
    {
        output.write_str(&prefix)?;
    }
    output.write_str(&field)
}

fn render_segment(
    state: &mut ExecutionState<'_>,
    control: &FormatControl,
    room: SizeLimit,
) -> Result<(String, Flow), FormatError> {
    let mut sink = StringSink::new();
    let flow = execute_control(state, control, &mut FormatOutput::new(&mut sink, room))?;
    Ok((sink.into_string(), flow))
}

fn separator_parameters(
    state: &mut ExecutionState<'_>,
    separator: &DirectiveModifiers,
    directive: &Directive,
) -> Result<(usize, Option<usize>), FormatError> {
    let synthetic = Directive {
        position: separator.position,
        parameters: separator.parameters.clone(),
        colon: true,
        at_sign: false,
        kind: DirectiveKind::Justification,
        function_name: None,
        body: DirectiveBody::None,
        terminator: None,
        layout_conflict: false,
    };
    let parameters = state.parameters(&synthetic)?;
    Ok((
        parameter_usize(&parameters, 0, 0, directive)?,
        match parameters.get(1) {
            None | Some(ResolvedParameter::Unsupplied) => None,
            Some(ResolvedParameter::Integer(_) | ResolvedParameter::Character(_)) => {
                Some(parameter_usize(&parameters, 1, 0, directive)?)
            }
        },
    ))
}

fn justify(
    pieces: &[String],
    mincol: usize,
    colinc: usize,
    minpad: usize,
    padchar: char,
    room: SizeLimit,
    directive: &Directive,
) -> Result<String, FormatError> {
    let widths = pieces
        .iter()
        .map(|piece| display_width(piece))
        .collect::<Vec<_>>();
    let text_width = widths
        .iter()
        .try_fold(0_usize, |sum, width| sum.checked_add(*width))
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    let gaps = pieces.len().saturating_sub(1);
    let minimum_padding = minpad
        .checked_mul(gaps)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    let required = text_width
        .checked_add(minimum_padding)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    let target = mincol.max(required);
    let width = if target <= mincol || colinc == 0 {
        target
    } else {
        let steps = (target - mincol)
            .checked_add(colinc - 1)
            .and_then(|distance| distance.checked_div(colinc))
            .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
        mincol
            .checked_add(
                steps
                    .checked_mul(colinc)
                    .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?,
            )
            .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?
    };
    // No pad below is longer than the field, so admitting it covers them all.
    room.admit(width, size_of::<char>()).map_err(|error| {
        FormatError::at(directive, FormatErrorKind::Print(PrintError::Object(error)))
    })?;
    let extra = width
        .checked_sub(text_width)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    if pieces.len() <= 1 && !directive.colon && !directive.at_sign {
        let piece = pieces.first().map_or("", String::as_str);
        return Ok(pad(padchar, extra) + piece);
    }
    let leading = usize::from(directive.colon);
    let trailing = usize::from(directive.at_sign);
    let slots = gaps
        .checked_add(leading)
        .and_then(|n| n.checked_add(trailing))
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidParameter))?;
    let distributable = extra.saturating_sub(minimum_padding);
    let share = distributable / slots;
    let remainder = distributable % slots;
    let mut padding = Vec::with_capacity(slots);
    for slot in 0..slots {
        let internal = slot >= leading && slot < leading + gaps;
        let takes_remainder = slot >= slots - remainder;
        padding.push(usize::from(internal) * minpad + share + usize::from(takes_remainder));
    }
    let mut result = String::new();
    let mut slot = 0;
    // The slot count above matches the leading, internal, and trailing pads emitted below.
    if leading == 1 {
        // check-added-lines: allow(index) leading + gaps + trailing equals padding.len().
        let amount = padding[slot];
        result.push_str(&pad(padchar, amount));
        slot += 1;
    }
    for (index, piece) in pieces.iter().enumerate() {
        result.push_str(piece);
        if index < gaps {
            // check-added-lines: allow(index) slot advances once per internal gap.
            let amount = padding[slot];
            result.push_str(&pad(padchar, amount));
            slot += 1;
        }
    }
    if trailing == 1 {
        // check-added-lines: allow(index) the trailing slot is counted above.
        let amount = padding[slot];
        result.push_str(&pad(padchar, amount));
    }
    Ok(result)
}

fn pad(character: char, count: usize) -> String {
    std::iter::repeat_n(character, count).collect()
}

fn display_width(text: &str) -> usize {
    text.rsplit('\n')
        .next()
        .map_or(0, |line| line.chars().count())
}
