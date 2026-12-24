use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, HeapRootedWord,
    MultipleValues, ObjectError, ObjectRef, StringObject, Word, classify_object, with_rooted_slice,
};
use ncl_printer::{LayoutText, capture_output};

use crate::executor::{
    ExecutionState, Flow, FormatError, FormatErrorKind, execute_argument_control,
};
use crate::model::{Directive, FormatControl};

use super::{
    FlowResult, Output, State, invalid_use, list_elements, object_error, string_value,
    with_rooted_words,
};

pub(super) fn execute(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
) -> FlowResult {
    if directive.colon || !directive.parameters.is_empty() {
        return Err(invalid_use(directive));
    }
    let control_word = state.take_argument(directive)?;
    let control_type = classify_object(state.ctx, control_word);
    if let ObjectRef::String(word) = control_type {
        execute_string_control(directive, state, output, StringObject::from_word(word))
    } else if directive.at_sign
        && matches!(control_type, ObjectRef::Function(_) | ObjectRef::Closure(_))
    {
        consume_with_function(directive, state, output, control_word)?;
        Ok(Flow::Continue)
    } else if !directive.at_sign
        && matches!(
            control_type,
            ObjectRef::Function(_) | ObjectRef::Closure(_) | ObjectRef::Symbol(_)
        )
    {
        execute_function_control(directive, state, output, control_word)
    } else {
        Err(FormatError::at(
            directive,
            FormatErrorKind::WrongArgumentType,
        ))
    }
}

pub(super) fn parse_control_argument(
    ctx: &ncl_object::ThreadContext,
    word: StringObject,
    directive: &Directive,
) -> Result<FormatControl, FormatError> {
    let control = string_value(ctx, word).map_err(|error| object_error(directive, error))?;
    crate::parser::parse(&control).map_err(|error| {
        FormatError::new(
            error.offset,
            error.directive,
            FormatErrorKind::Parse(error.kind),
        )
    })
}

fn execute_string_control(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
    control_word: StringObject,
) -> FlowResult {
    let parsed = parse_control_argument(state.ctx, control_word, directive)?;
    let flow = if directive.at_sign {
        execute_argument_control(state, &parsed, output)?
    } else {
        let list = state.take_argument(directive)?;
        let arguments = list_elements(state.ctx, list, directive)?;
        let runtime = state.runtime;
        let frames = state.frames.clone();
        with_rooted_words(state.ctx, &arguments, directive, |ctx, rooted| {
            let mut nested = ExecutionState {
                arguments: rooted,
                index: 0,
                labelled_tail: false,
                frames,
                ctx,
                runtime,
            };
            execute_argument_control(&mut nested, &parsed, output)
        })?
    };
    Ok(if flow == Flow::Escape {
        Flow::Continue
    } else {
        flow
    })
}

fn execute_function_control(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
    control_word: Word,
) -> FlowResult {
    let list = state.take_argument(directive)?;
    let arguments = list_elements(state.ctx, list, directive)?;
    let layout = output.recording.is_some();
    let (text, _) = apply_captured(state.ctx, state.runtime, control_word, &arguments, layout)
        .map_err(|error| object_error(directive, error))?;
    output.write_captured(text)?;
    Ok(Flow::Continue)
}

/// Apply a format function to the remaining arguments and consume the ones it
/// used, which is all but the tail it returns.
pub(super) fn consume_with_function(
    directive: &Directive,
    state: &mut State<'_>,
    output: &mut Output<'_>,
    function: Word,
) -> Result<(), FormatError> {
    let arguments = state.arguments.get(state.index..).unwrap_or_default();
    let layout = output.recording.is_some();
    let (text, tail) = apply_captured(state.ctx, state.runtime, function, arguments, layout)
        .map_err(|error| object_error(directive, error))?;
    let unused = list_elements(state.ctx, tail.get(), directive)?.len();
    state.index += state.remaining().saturating_sub(unused);
    output.write_captured(text)
}

/// Call a format function on a fresh string output stream and return its output,
/// which keeps layout operators when `layout` is true, with the value of the
/// call.
pub fn apply_captured(
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    function: Word,
    arguments: &[Word],
    layout: bool,
) -> Result<(LayoutText, HeapRootedWord), ObjectError> {
    let function = HeapRootedWord::new(ctx, function)?;
    with_rooted_slice(ctx, arguments, |ctx, arguments| {
        capture_output(ctx, runtime, layout, |ctx, stream| {
            let tail = apply_to_stream(ctx, runtime, function.get(), stream.get(), arguments)?;
            HeapRootedWord::new(ctx, tail)
        })
    })
}

/// Apply a format function to `stream` followed by `arguments`.
pub fn apply_to_stream(
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    function: Word,
    stream: Word,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let mut words = Vec::with_capacity(arguments.len() + 2);
    words.push(function);
    words.push(stream);
    words.extend_from_slice(arguments);
    with_rooted_slice(ctx, &words, |ctx, words| {
        let (function, call_arguments) = words.split_first().ok_or(ObjectError::TypeError)?;
        let designator = FunctionDesignator::try_from_word(ctx, *function)?;
        let mut caller = BuiltinFunctionCaller;
        let mut values = MultipleValues::new();
        caller.call_function(
            ctx,
            runtime,
            designator,
            FunctionArguments::new(call_arguments),
            &mut values,
        )
    })
}
