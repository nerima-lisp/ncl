use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, FunctionObject,
    MultipleValues, ObjectError, ObjectRef, StringObject, Word, classify_object, with_root,
    with_rooted_slice,
};

use crate::executor::{ExecutionState, Flow, FormatError, FormatErrorKind, execute_control};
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
        execute_control(state, &parsed, output)?
    } else {
        let list = state.take_argument(directive)?;
        let arguments = list_elements(state.ctx, list, directive)?;
        let runtime = state.runtime;
        let frames = state.frames.clone();
        with_rooted_words(state.ctx, &arguments, directive, |ctx, rooted| {
            let mut nested = ExecutionState {
                arguments: rooted,
                index: 0,
                frames,
                ctx,
                runtime,
            };
            execute_control(&mut nested, &parsed, output)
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
    let text = call_formatter(
        directive,
        state.ctx,
        state.runtime,
        control_word,
        &arguments,
    )?;
    output.write_str(&text)?;
    Ok(Flow::Continue)
}

fn call_formatter(
    directive: &Directive,
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    control_word: Word,
    arguments: &[Word],
) -> Result<String, FormatError> {
    apply_to_string(ctx, runtime, control_word, arguments)
        .map_err(|error| object_error(directive, error))
}

/// Call a format function on a fresh string output stream and return its output.
pub fn apply_to_string(
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    function: Word,
    arguments: &[Word],
) -> Result<String, ObjectError> {
    let mut function = function;
    with_root(ctx, &mut function, |ctx, function| {
        with_rooted_slice(ctx, arguments, |ctx, rooted_arguments| {
            let mut stream = call_stream_builtin(ctx, runtime, "MAKE-STRING-OUTPUT-STREAM", &[])?;
            with_root(ctx, &mut stream, |ctx, stream| {
                apply_to_stream(ctx, runtime, *function, *stream, rooted_arguments)?;
                let text =
                    call_stream_builtin(ctx, runtime, "GET-OUTPUT-STREAM-STRING", &[*stream])?;
                string_value(ctx, StringObject::from_word(text))
            })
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
) -> Result<(), ObjectError> {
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
        )?;
        Ok(())
    })
}

fn call_stream_builtin(
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ncl_object::Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)
        .and_then(FunctionObject::try_from)?;
    runtime.call_builtin(ctx, function, arguments)
}
