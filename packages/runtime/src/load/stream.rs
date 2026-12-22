//! `LOAD` from a stream that does not name a file.

use ncl_object::{
    HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime as ObjectRuntime,
    ThreadContext, Word, classify_object,
};

use super::support::call_output_builtin;
use super::{FileLoadOptions, TopLevelMode, signal_file_failure, source_forms_with_print};
use crate::{Runtime, file_environment};

/// `word` rooted, when it is a stream with no pathname to load instead.
pub(super) fn source(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    word: Word,
) -> Result<Option<HeapRootedWord>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Stream(_)) {
        return Ok(None);
    }
    let stream = HeapRootedWord::new(ctx, word)?;
    let has_pathname = ncl_lib_pathnames::resolve_pathname(ctx, object, stream.get()).is_ok();
    Ok((!has_pathname).then_some(stream))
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
        let loaded = source_forms_with_print(
            runtime,
            &text,
            TopLevelMode::Execute,
            options.print_results,
            true,
        );
        let restored = runtime.context.leave_progv();
        let value = loaded?;
        restored?;
        Ok(value)
    });
    match loaded {
        Ok(_) => {
            values.set(&[Word::TRUE]);
            Ok(Word::TRUE)
        }
        Err(error) => Err(signal_file_failure(ctx, object, runtime, stream, error)),
    }
}
