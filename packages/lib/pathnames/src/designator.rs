//! Reading pathname designators: strings, pathnames, and streams opened on files.

use std::path::Path;

use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, FunctionObject,
    Instance, LispError, MultipleValues, ObjectError, ObjectRef, ObjectType, Runtime,
    ThreadContext, Word, classify_object, slot_ref, with_root,
};

use crate::logical::{
    is_logical_pathname, logical_host_registered, logical_pathname_from_namestring,
    valid_logical_namestring,
};
use crate::pathname::{TYPE_ONLY_SLOT, is_pathname, pathname_from_path, string_to_rust};

/// The namestring behind a pathname designator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Designated {
    /// A host namestring. `type_only` marks a last part that is a type without a name.
    Host { text: String, type_only: bool },
    /// A namestring in upper case whose host is a registered logical host.
    Logical(String),
}

/// The active characters of a string, or `None` for any other object.
pub fn string_text(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ObjectError> {
    Ok(ncl_arrays::string_text(ctx, word)?.map(String::from_iter))
}

fn names_logical_host(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    text: &str,
) -> Result<bool, ObjectError> {
    let Some((host, _)) = text.split_once(':') else {
        return Ok(false);
    };
    Ok(valid_logical_namestring(text) && logical_host_registered(ctx, runtime, host)?)
}

/// The pathname a stream was opened on, or `None` for any other object.
///
/// The stream library registers the reader, so this crate needs no dependency on it.
pub fn stream_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Option<Word>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Stream(_)) {
        return Ok(None);
    }
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        let Some(function) = runtime.function(ctx, "NCL-EXT", "%STREAM-PATHNAME") else {
            return Ok(None);
        };
        let designator = FunctionDesignator::Function(FunctionObject::try_from(function)?);
        let pathname = BuiltinFunctionCaller.call_function(
            ctx,
            runtime,
            designator,
            FunctionArguments::new(&[word.get()]),
            &mut MultipleValues::new(),
        )?;
        Ok((pathname != Word::NIL).then_some(pathname))
    })
}

fn not_a_designator(ctx: &mut ThreadContext, datum: Word) -> ObjectError {
    let expected = if matches!(classify_object(ctx, datum), ObjectRef::Instance(_)) {
        ObjectType::Instance
    } else {
        ObjectType::String
    };
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    ObjectError::TypeError
}

/// Read a designator without translating or merging it.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname.
pub fn read(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Designated, ObjectError> {
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        if let Some(text) = string_text(ctx, word.get())? {
            return Ok(if names_logical_host(ctx, runtime, &text)? {
                Designated::Logical(text.to_ascii_uppercase())
            } else {
                Designated::Host {
                    text,
                    type_only: false,
                }
            });
        }
        let opened = stream_pathname(ctx, runtime, word.get())?;
        let designator = word.get();
        let mut pathname = opened.unwrap_or(designator);
        with_root(ctx, &mut pathname, |ctx, pathname| {
            if !is_pathname(ctx, runtime, pathname.get())? {
                return Err(not_a_designator(ctx, word.get()));
            }
            let logical = is_logical_pathname(ctx, runtime, pathname.get())?;
            let instance = Instance::from_word(pathname.get());
            let text = string_to_rust(ctx, slot_ref(ctx, instance, 0)?)?;
            if logical {
                return Ok(Designated::Logical(text));
            }
            let type_only = slot_ref(ctx, instance, TYPE_ONLY_SLOT)? != Word::NIL;
            Ok(Designated::Host { text, type_only })
        })
    })
}

/// The `PATHNAME` instance a designator denotes, which is the designator itself when it is one.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname.
pub fn pathname_from_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Word, ObjectError> {
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        if let Some(pathname) = stream_pathname(ctx, runtime, word.get())? {
            return Ok(pathname);
        }
        if is_pathname(ctx, runtime, word.get())? {
            return Ok(word.get());
        }
        match read(ctx, runtime, word.get())? {
            Designated::Logical(text) => {
                logical_pathname_from_namestring(ctx, runtime, &text, word)
            }
            Designated::Host { text, .. } => pathname_from_path(ctx, runtime, Path::new(&text)),
        }
    })
}
