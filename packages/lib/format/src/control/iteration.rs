use std::borrow::Cow;

use ncl_object::{
    HeapRootedWord, ObjectRef, Runtime, StringObject, ThreadContext, Word, classify_object,
};

use crate::executor::{
    ControlFrame, ExecutionState, Flow, FormatError, execute_argument_control, execute_control,
};
use crate::model::{Directive, DirectiveBody, FormatControl, TerminatorKind};

use super::recursive::{consume_with_function, parse_control_argument};
use super::{
    FlowResult, Output, State, invalid_use, iteration_limit, list_elements, object_error,
    with_rooted_words,
};

/// What one iteration step runs: the body between the braces, or the control
/// that an empty body takes from the arguments.
enum Body<'a> {
    Control(Cow<'a, FormatControl>),
    Function(HeapRootedWord),
}

fn run_body(
    directive: &Directive,
    state: &mut State<'_>,
    body: &Body<'_>,
    output: &mut Output<'_>,
) -> FlowResult {
    match body {
        Body::Control(Cow::Borrowed(control)) => execute_control(state, control, output),
        Body::Control(Cow::Owned(control)) => execute_argument_control(state, control, output),
        Body::Function(function) => {
            consume_with_function(directive, state, output, function.get())?;
            Ok(Flow::Continue)
        }
    }
}

pub(super) fn execute(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
) -> FlowResult {
    let parameters = state.parameters(directive)?;
    if parameters.len() > 1 {
        return Err(crate::executor::FormatError::at(
            directive,
            crate::executor::FormatErrorKind::InvalidParameter,
        ));
    }
    let limit = iteration_limit(&parameters, directive)?;
    let Some(terminator) = directive.terminator else {
        return Err(invalid_use(directive));
    };
    if terminator.kind != TerminatorKind::RightBrace || terminator.at_sign {
        return Err(invalid_use(directive));
    }
    let DirectiveBody::Sequence(body) = &directive.body else {
        return Err(invalid_use(directive));
    };
    let force_once = terminator.colon && limit != Some(0);
    let body = if body.parts.is_empty() {
        argument_body(directive, state)?
    } else {
        Body::Control(Cow::Borrowed(body))
    };
    let body = &body;
    match (directive.colon, directive.at_sign) {
        (false, false) => list_iteration(directive, state, output, body, limit, force_once),
        (false, true) => rest_iteration(directive, state, output, body, limit, force_once),
        (true, false) => sublist_iteration(directive, state, output, body, limit, force_once),
        (true, true) => rest_sublist_iteration(directive, state, output, body, limit, force_once),
    }
}

/// The control string or function an empty `~{~}` body takes from the arguments.
fn argument_body(
    directive: &Directive,
    state: &mut State<'_>,
) -> Result<Body<'static>, FormatError> {
    let word = state.take_argument(directive)?;
    let control_type = classify_object(state.ctx, word);
    if let ObjectRef::String(word) = control_type {
        parse_control_argument(state.ctx, StringObject::from_word(word), directive)
            .map(|control| Body::Control(Cow::Owned(control)))
    } else if matches!(control_type, ObjectRef::Function(_) | ObjectRef::Closure(_)) {
        HeapRootedWord::new(state.ctx, word)
            .map(Body::Function)
            .map_err(|error| object_error(directive, error))
    } else {
        Err(FormatError::at(
            directive,
            crate::executor::FormatErrorKind::WrongArgumentType,
        ))
    }
}

fn list_iteration(
    d: &Directive,
    s: &mut State<'_>,
    o: &mut Output<'_>,
    body: &Body<'_>,
    limit: Option<usize>,
    force: bool,
) -> FlowResult {
    let list = s.take_argument(d)?;
    let values = list_elements(s.ctx, list, d)?;
    let runtime = s.runtime;
    let mut frames = s.frames.clone();
    frames.push(ControlFrame::Iteration {
        colon: false,
        at_sign: false,
        last_sublist: false,
    });
    with_rooted_words(s.ctx, &values, d, |ctx, rooted| {
        let mut local = ExecutionState {
            arguments: rooted,
            index: 0,
            labelled_tail: false,
            frames,
            ctx,
            runtime,
        };
        let mut repetitions = 0;
        loop {
            if limit.is_some_and(|max| repetitions >= max)
                || (local.remaining() == 0 && !(force && repetitions == 0))
            {
                break Ok(Flow::Continue);
            }
            let index = local.index;
            repetitions += 1;
            match run_body(d, &mut local, body, o)? {
                Flow::Continue if local.remaining() == 0 => {
                    break Ok(Flow::Continue);
                }
                Flow::Continue if limit.is_none() && local.index == index => {
                    break Err(invalid_use(d));
                }
                Flow::Continue => {}
                Flow::Escape => break Ok(Flow::Continue),
                Flow::EscapeIterations => {
                    break Ok(Flow::EscapeIterations);
                }
            }
        }
    })
}

fn rest_iteration(
    d: &Directive,
    s: &mut State<'_>,
    o: &mut Output<'_>,
    body: &Body<'_>,
    limit: Option<usize>,
    force: bool,
) -> FlowResult {
    s.frames.push(ControlFrame::Iteration {
        colon: false,
        at_sign: true,
        last_sublist: false,
    });
    let result = (|| {
        let mut repetitions = 0;
        loop {
            if limit.is_some_and(|max| repetitions >= max)
                || (s.remaining() == 0 && !(force && repetitions == 0))
            {
                break Ok(Flow::Continue);
            }
            let index = s.index;
            repetitions += 1;
            match run_body(d, s, body, o)? {
                Flow::Continue if s.remaining() == 0 => break Ok(Flow::Continue),
                Flow::Continue if limit.is_none() && s.index == index => {
                    break Err(invalid_use(d));
                }
                Flow::Continue => {}
                Flow::Escape => break Ok(Flow::Continue),
                Flow::EscapeIterations => break Ok(Flow::EscapeIterations),
            }
        }
    })();
    let _ = s.frames.pop();
    result
}

fn sublist_iteration(
    d: &Directive,
    s: &mut State<'_>,
    o: &mut Output<'_>,
    body: &Body<'_>,
    limit: Option<usize>,
    force: bool,
) -> FlowResult {
    let list = s.take_argument(d)?;
    let sublists = list_elements(s.ctx, list, d)?;
    let runtime = s.runtime;
    let frames = s.frames.clone();
    with_rooted_words(s.ctx, &sublists, d, |ctx, rooted| {
        for (index, sublist) in rooted.iter().copied().enumerate() {
            if limit.is_some_and(|max| index >= max) {
                break;
            }
            let args = list_elements(ctx, sublist, d)?;
            let flow = sublist_body(
                ctx,
                SublistRequest {
                    runtime,
                    arguments: &args,
                    frames: &frames,
                    body,
                    directive: d,
                    at_sign: false,
                    last_sublist: index + 1 == rooted.len(),
                },
                o,
            )?;
            if flow == Flow::EscapeIterations {
                break;
            }
        }
        if rooted.is_empty() && force && limit != Some(0) {
            sublist_body(
                ctx,
                SublistRequest {
                    runtime,
                    arguments: &[],
                    frames: &frames,
                    body,
                    directive: d,
                    at_sign: false,
                    last_sublist: true,
                },
                o,
            )?;
        }
        Ok(Flow::Continue)
    })
}

fn rest_sublist_iteration(
    d: &Directive,
    s: &mut State<'_>,
    o: &mut Output<'_>,
    body: &Body<'_>,
    limit: Option<usize>,
    force: bool,
) -> FlowResult {
    let mut repetitions = 0;
    loop {
        if limit.is_some_and(|max| repetitions >= max) {
            break;
        }
        if s.remaining() == 0 {
            if force && repetitions == 0 {
                sublist_body(
                    s.ctx,
                    SublistRequest {
                        runtime: s.runtime,
                        arguments: &[],
                        frames: &s.frames,
                        body,
                        directive: d,
                        at_sign: true,
                        last_sublist: true,
                    },
                    o,
                )?;
            }
            break;
        }
        let sublist = s.take_argument(d)?;
        let last_sublist = s.remaining() == 0;
        let args = list_elements(s.ctx, sublist, d)?;
        let flow = rest_sublist_body(d, s, body, o, &args, last_sublist)?;
        repetitions += 1;
        if flow == Flow::EscapeIterations {
            break;
        }
    }
    Ok(Flow::Continue)
}

fn rest_sublist_body(
    d: &Directive,
    s: &mut State<'_>,
    body: &Body<'_>,
    o: &mut Output<'_>,
    args: &[Word],
    last_sublist: bool,
) -> FlowResult {
    sublist_body(
        s.ctx,
        SublistRequest {
            runtime: s.runtime,
            arguments: args,
            frames: &s.frames,
            body,
            directive: d,
            at_sign: true,
            last_sublist,
        },
        o,
    )
}

#[derive(Clone, Copy)]
struct SublistRequest<'a> {
    runtime: &'a Runtime,
    arguments: &'a [Word],
    frames: &'a [ControlFrame],
    body: &'a Body<'a>,
    directive: &'a Directive,
    at_sign: bool,
    last_sublist: bool,
}

fn sublist_body(
    ctx: &mut ThreadContext,
    request: SublistRequest<'_>,
    output: &mut Output<'_>,
) -> Result<Flow, FormatError> {
    let mut frames = request.frames.to_vec();
    frames.push(ControlFrame::Iteration {
        colon: true,
        at_sign: request.at_sign,
        last_sublist: request.last_sublist,
    });
    with_rooted_words(ctx, request.arguments, request.directive, |ctx, rooted| {
        let mut local = ExecutionState {
            arguments: rooted,
            index: 0,
            labelled_tail: false,
            frames,
            ctx,
            runtime: request.runtime,
        };
        run_body(request.directive, &mut local, request.body, output)
    })
}
