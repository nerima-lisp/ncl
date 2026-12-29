//! `LOAD` from a stream.

use ncl_object::{
    HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime as ObjectRuntime,
    ThreadContext, Word, classify_object,
};

use super::support::write_standard_output;
use super::{FileLoadOptions, TopLevelMode, signal_file_failure, source_forms_with_print};
use crate::{Evaluation, RuntimeError, file_environment};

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
    super::limited::read_stream(ctx, object, stream)
}

fn contents(
    runtime: &mut Evaluation<'_>,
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
    runtime: &mut Evaluation<'_>,
    object: &ObjectRuntime,
    stream: &HeapRootedWord,
    options: FileLoadOptions,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let text = read_to_end(runtime.context, object, stream)?;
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
        Err(error) => Err(signal_file_failure(
            runtime.context,
            object,
            &runtime.access.evaluator,
            stream,
            error,
        )),
    }
}
