use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, HeapRootedWord,
    MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word, make_bignum_from_i128,
    pop_root, push_root, with_root, with_rooted_slice,
};
use ncl_printer::capture_output;

use crate::executor::{ExecutionState, FormatOutput, ResolvedParameter};
use crate::model::Directive;
use crate::{FormatError, FormatErrorKind};

pub(super) fn execute(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    let name = directive
        .function_name
        .as_deref()
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))?;
    let (package_name, symbol_name) = parse_name(name)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))?;
    let package = state
        .runtime
        .find_package(state.ctx, package_name)
        .ok_or_else(|| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))?;
    let runtime = state.runtime;
    let found = Package::from_word(package)
        .find_symbol_by_name(state.ctx, symbol_name)
        .map_err(|_| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))?;
    let Some((mut symbol, _)) = found else {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    };
    let parameters = state.parameters(directive)?;
    let value = state.take_argument(directive)?;
    let mut failure = None;
    let rooted = with_root(state.ctx, &mut symbol, |ctx, symbol| {
        let mut value = value;
        with_root(ctx, &mut value, |ctx, value| {
            match with_parameter_words(ctx, runtime, &parameters, directive, |ctx, words| {
                write_named_result(directive, ctx, runtime, *symbol, *value, words, output)
            }) {
                Ok(()) => Ok(()),
                Err(error) => {
                    failure = Some(error);
                    Err(ObjectError::TypeError)
                }
            }
        })
    });
    if let Some(error) = failure {
        return Err(error);
    }
    rooted.map_err(|_| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse))
}

fn write_named_result(
    directive: &Directive,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: Word,
    value: Word,
    parameters: &[Word],
    output: &mut FormatOutput<'_>,
) -> Result<(), FormatError> {
    let layout = output.recording.is_some();
    let captured = (|| {
        let symbol = HeapRootedWord::new(ctx, symbol)?;
        let value = HeapRootedWord::new(ctx, value)?;
        capture_output(ctx, runtime, layout, |ctx, stream| {
            let designator = FunctionDesignator::try_from_word(ctx, symbol.get())?;
            let flag = |set: bool| if set { Word::TRUE } else { Word::NIL };
            let mut arguments = vec![
                stream.get(),
                value.get(),
                flag(directive.colon),
                flag(directive.at_sign),
            ];
            arguments.extend_from_slice(parameters);
            BuiltinFunctionCaller.call_function(
                ctx,
                runtime,
                designator,
                FunctionArguments::new(&arguments),
                &mut MultipleValues::new(),
            )
        })
    })();
    let (text, _) = captured.map_err(|_: ObjectError| {
        FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse)
    })?;
    output.write_captured(text)
}

/// Split `name` into a package name and a symbol name at its first `:` or `::`
/// (`CLHS` 22.3.5.4); later colons belong to the symbol name.
fn parse_name(name: &str) -> Option<(&str, &str)> {
    let (package, symbol) = name
        .split_once(':')
        .map_or(("COMMON-LISP-USER", name), |(package, symbol)| {
            (package, symbol.strip_prefix(':').unwrap_or(symbol))
        });
    (!package.is_empty() && !symbol.is_empty()).then_some((package, symbol))
}

fn with_parameter_words<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    parameters: &[ResolvedParameter],
    directive: &Directive,
    execute: impl FnOnce(&mut ThreadContext, &[Word]) -> Result<T, FormatError>,
) -> Result<T, FormatError> {
    let mut words = Vec::with_capacity(parameters.len());
    let mut roots = Vec::new();
    let build = (|| {
        for parameter in parameters {
            match parameter {
                ResolvedParameter::Integer(value) if is_fixnum(*value) => {
                    words.push(Word::fixnum(*value));
                }
                ResolvedParameter::Integer(value) => {
                    let number = make_bignum_from_i128(ctx, runtime, i128::from(*value))
                        .map_err(|_| FormatError::at(directive, FormatErrorKind::InvalidParameter))?
                        .as_word();
                    let mut number = Box::new(number);
                    let token = push_root(ctx, &mut number);
                    words.push(*number);
                    roots.push((words.len() - 1, number, token));
                }
                ResolvedParameter::Character(character) => {
                    words.push(Word::character(u32::from(*character)));
                }
                ResolvedParameter::Unsupplied => words.push(Word::NIL),
            }
        }
        Ok(())
    })();
    let result = build.and_then(|()| {
        // Each root index is captured immediately after its word is appended.
        for (index, number, _) in &roots {
            // check-added-lines: allow(index) index is captured after push; words is not shortened.
            words[*index] = **number;
        }
        let mut failure = None;
        let rooted = with_rooted_slice(ctx, &words, |ctx, rooted| match execute(ctx, rooted) {
            Ok(value) => Ok(value),
            Err(error) => {
                failure = Some(error);
                Err(ObjectError::TypeError)
            }
        });
        failure.map_or_else(
            || rooted.map_err(|_| FormatError::at(directive, FormatErrorKind::InvalidDirectiveUse)),
            Err,
        )
    });
    let mut root_failure = false;
    for (_, _, token) in roots.into_iter().rev() {
        root_failure |= !pop_root(ctx, token);
    }
    if root_failure {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidDirectiveUse,
        ));
    }
    result
}

fn is_fixnum(value: i64) -> bool {
    (-(1_i64 << 62)..(1_i64 << 62)).contains(&value)
}
