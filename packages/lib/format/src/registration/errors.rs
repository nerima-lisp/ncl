//! The conditions that FORMAT failures signal.

use ncl_object::typed::{
    ConditionErrorData, FormatErrorCause, FormatErrorData, FormatParseError, FormatPrintError,
    LispError, StreamError,
};
use ncl_object::{
    HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, make_cons, with_root,
};
use ncl_printer::PrintError;

use crate::{FormatError, FormatErrorKind, ParseErrorKind};

pub(super) fn format_error_to_object_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: &FormatError,
    format_control: Word,
    arguments: &[Word],
    stream: Option<Word>,
) -> ObjectError {
    // An exhausted size limit is a storage condition, not a FORMAT error.
    let exhausted = matches!(
        error.kind,
        FormatErrorKind::Print(PrintError::Object(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded,
        )))
    );
    let Some(cause) = format_error_cause(&error.kind).filter(|_| !exhausted) else {
        return ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded);
    };
    if let Some(mut stream) = stream {
        return match with_root(ctx, &mut stream, |ctx, stream| {
            Ok(record_format_error(
                ctx,
                runtime,
                error,
                cause,
                format_control,
                arguments,
                Some(*stream),
            ))
        }) {
            Ok(error) | Err(error) => error,
        };
    }
    record_format_error(ctx, runtime, error, cause, format_control, arguments, None)
}

pub(super) const fn stream_write_error_to_object_error(
    ctx: &mut ThreadContext,
    stream: Word,
    error: ObjectError,
) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::StreamError {
        kind: StreamError::Io,
        stream,
    }));
    error
}

fn record_format_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: &FormatError,
    cause: FormatErrorCause,
    format_control: Word,
    arguments: &[Word],
    stream: Option<Word>,
) -> ObjectError {
    if let FormatErrorKind::NotAList(datum) = error.kind {
        return match list_type_error(ctx, runtime, datum) {
            Ok(error) | Err(error) => error,
        };
    }
    let format_arguments = match format_argument_list(ctx, runtime, arguments) {
        Ok(arguments) => arguments,
        Err(error) => return error,
    };
    ctx.set_pending_lisp_error(LispError::FormatError(FormatErrorData {
        cause,
        position: error.position,
        directive: error.directive,
        format_control,
        format_arguments,
        stream,
    }));
    match &error.kind {
        FormatErrorKind::Print(PrintError::Object(error)) => *error,
        FormatErrorKind::Parse(_)
        | FormatErrorKind::MissingArgument
        | FormatErrorKind::WrongArgumentType
        | FormatErrorKind::InvalidParameter
        | FormatErrorKind::InvalidDirectiveUse
        | FormatErrorKind::ImproperList
        | FormatErrorKind::NotAList(_)
        | FormatErrorKind::LabelledTail
        | FormatErrorKind::Print(
            PrintError::Sink(_) | PrintError::NotReadable(_) | PrintError::Circularity,
        ) => ObjectError::TypeError,
    }
}

/// Record that `datum` is not of the type `LIST`.
fn list_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
) -> Result<ObjectError, ObjectError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (expected_type, _) = Package::from_word(package).intern(ctx, runtime, "LIST")?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Ok(ObjectError::TypeError)
}

fn format_argument_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    ncl_object::with_rooted_slice(ctx, arguments, |ctx, arguments| {
        let list = HeapRootedWord::new(ctx, Word::NIL)?;
        for argument in arguments.iter().rev() {
            list.set(make_cons(ctx, runtime, *argument, list.get())?);
        }
        Ok(list.get())
    })
}

const fn format_error_cause(error: &FormatErrorKind) -> Option<FormatErrorCause> {
    Some(match error {
        FormatErrorKind::Parse(kind) => FormatErrorCause::Parse(match kind {
            ParseErrorKind::UnterminatedDirective => FormatParseError::UnterminatedDirective,
            ParseErrorKind::InvalidParameter => FormatParseError::InvalidParameter,
            ParseErrorKind::MissingDirective => FormatParseError::MissingDirective,
            ParseErrorKind::UnknownDirective => FormatParseError::UnknownDirective,
            ParseErrorKind::UnexpectedTerminator => FormatParseError::UnexpectedTerminator,
            ParseErrorKind::UnterminatedConstruct { expected } => {
                FormatParseError::UnterminatedConstruct {
                    expected: *expected,
                }
            }
            ParseErrorKind::UnterminatedFunctionName => FormatParseError::UnterminatedFunctionName,
            ParseErrorKind::NestingLimit => return None,
        }),
        FormatErrorKind::MissingArgument => FormatErrorCause::MissingArgument,
        FormatErrorKind::WrongArgumentType => FormatErrorCause::WrongArgumentType,
        FormatErrorKind::InvalidParameter => FormatErrorCause::InvalidParameter,
        FormatErrorKind::InvalidDirectiveUse => FormatErrorCause::InvalidDirectiveUse,
        FormatErrorKind::ImproperList
        | FormatErrorKind::NotAList(_)
        | FormatErrorKind::LabelledTail => FormatErrorCause::ImproperList,
        FormatErrorKind::Print(PrintError::Object(error)) => {
            FormatErrorCause::Print(FormatPrintError::Object(*error))
        }
        FormatErrorKind::Print(PrintError::Sink(_)) => {
            FormatErrorCause::Print(FormatPrintError::Sink)
        }
        FormatErrorKind::Print(PrintError::NotReadable(_)) => {
            FormatErrorCause::Print(FormatPrintError::NotReadable)
        }
        FormatErrorKind::Print(PrintError::Circularity) => {
            FormatErrorCause::Print(FormatPrintError::Circularity)
        }
    })
}
