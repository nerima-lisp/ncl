//! `LOAD` from a stream.

use ncl_object::{
    HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime as ObjectRuntime,
    ThreadContext, Word, classify_object,
};

use super::support::{call_output_builtin, write_standard_output};
use super::{FileLoadOptions, TopLevelMode, signal_file_failure, source_forms_with_print};
use crate::{Runtime, RuntimeError, file_environment};

/// `word` rooted, when it is a stream. A stream carries no pathname, so its
/// characters are the only source.
pub(super) fn source(
    ctx: &ThreadContext,
    word: Word,
) -> Result<Option<HeapRootedWord>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Stream(_)) {
        return Ok(None);
    }
    HeapRootedWord::new(ctx, word).map(Some)
}

fn read_to_end(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    stream: &HeapRootedWord,
) -> Result<String, ObjectError> {
    let mut text = String::new();
    loop {
        let next = call_output_builtin(
            ctx,
            object,
            "READ-CHAR",
            &[stream.get(), Word::NIL, Word::NIL],
        )?;
        let ObjectRef::Character(code) = classify_object(ctx, next) else {
            return Ok(text);
        };
        text.push(char::from_u32(code).ok_or(ObjectError::Layout)?);
    }
}

fn contents(
    runtime: &mut Runtime,
    text: &str,
    options: FileLoadOptions,
) -> Result<(), RuntimeError> {
    if options.verbose {
        write_standard_output(runtime, "; Loading contents of a stream\n")?;
    }
    source_forms_with_print(
        runtime,
        text,
        TopLevelMode::Execute,
        options.print_results,
        true,
    )?;
    if options.verbose {
        write_standard_output(runtime, "; Finished loading a stream\n")?;
    }
    Ok(())
}

pub(super) fn load(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    runtime: &mut Runtime,
    stream: &HeapRootedWord,
    options: FileLoadOptions,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let text = read_to_end(ctx, object, stream)?;
    let loaded = file_environment::enter_stream_load(runtime).and_then(|()| {
        let loaded = contents(runtime, &text, options);
        let restored = runtime.context.leave_progv();
        loaded?;
        restored?;
        Ok(())
    });
    match loaded {
        Ok(()) => {
            values.set(&[Word::TRUE]);
            Ok(Word::TRUE)
        }
        Err(error) => Err(signal_file_failure(ctx, object, runtime, stream, error)),
    }
}
