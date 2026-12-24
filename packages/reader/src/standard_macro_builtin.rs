//! The functions `GET-MACRO-CHARACTER` returns for standard macro characters.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Package, Parameter,
    ParameterType, Runtime, RustBuiltin, ThreadContext, Word, symbol_function,
    with_heap_rooted_slice,
};

use crate::LispStreamSource;
use crate::builtin_support::{character_argument, dynamic_read_options, signal_reader_error};
use crate::dispatch::{read_sharp, read_user_dispatch};
use crate::error::ReadError;
use crate::macro_table::{MacroEntry, macro_entry};
use crate::reader::{ReaderLabels, read_standard_macro};
use crate::readtable::readtable_from_word;

const PARAMETERS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("STREAM"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("CHAR"),
        ty: ParameterType::Any,
    },
];

const DISPATCH_NAME: &str = "%READ-DISPATCH";

/// The builtin standing for each standard macro character.
const STANDARD: [(char, &str, RustBuiltin); 8] = [
    ('(', "%READ-LEFT-PAREN", standard_builtin::<'('>),
    (')', "%READ-RIGHT-PAREN", standard_builtin::<')'>),
    ('\'', "%READ-QUOTE", standard_builtin::<'\''>),
    ('`', "%READ-BACKQUOTE", standard_builtin::<'`'>),
    (',', "%READ-COMMA", standard_builtin::<','>),
    ('"', "%READ-STRING", standard_builtin::<'"'>),
    (';', "%READ-SEMICOLON", standard_builtin::<';'>),
    ('#', "%READ-SHARP", standard_builtin::<'#'>),
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for (_, name, function) in STANDARD {
        register_one(ctx, runtime, name, function)?;
    }
    register_one(ctx, runtime, DISPATCH_NAME, dispatch_builtin)
}

fn register_one(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    function: RustBuiltin,
) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::fixed(PARAMETERS),
                    convention: BuiltinConvention::Adapted,
                },
                function,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )
        .map(|_| ())
}

fn registered_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "NCL-EXT")
        .ok_or(ObjectError::PackageConflict)?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    symbol_function(ctx, symbol)
}

pub fn standard_macro_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    origin: char,
) -> Result<Word, ObjectError> {
    let (_, name, _) = STANDARD
        .iter()
        .find(|(character, _, _)| *character == origin)
        .ok_or(ObjectError::Layout)?;
    registered_function(ctx, runtime, name)
}

pub fn dispatch_macro_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Word, ObjectError> {
    registered_function(ctx, runtime, DISPATCH_NAME)
}

/// Report a macro function's result: no values when it produced nothing.
fn finish(
    ctx: &mut ThreadContext,
    values: &mut MultipleValues,
    stream: Option<&HeapRootedWord>,
    result: Result<Option<Word>, ReadError>,
) -> Result<Word, ObjectError> {
    match result {
        Ok(Some(value)) => Ok(value),
        Ok(None) => {
            values.set(&[]);
            Ok(Word::NIL)
        }
        Err(error) => {
            signal_reader_error(ctx, &error, stream.map_or(Word::NIL, HeapRootedWord::get))
        }
    }
}

fn standard_builtin<const ORIGIN: char>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.get(1))?;
        let result = stream_source(ctx, arguments.first()).and_then(|mut source| {
            let (options, readtable) = dynamic_read_options(ctx, runtime)?;
            options.set_open_backquotes(None);
            let mut labels = ReaderLabels::new();
            read_standard_macro(
                ctx,
                runtime,
                &mut source,
                &options,
                &readtable,
                &mut labels,
                ORIGIN,
                ch,
            )
            .map(|datum| datum.map(|datum| datum.word))
        });
        finish(ctx, values, arguments.first(), result)
    })
}

fn stream_source(
    ctx: &ThreadContext,
    stream: Option<&HeapRootedWord>,
) -> Result<LispStreamSource, ReadError> {
    LispStreamSource::new(ctx, stream.map_or(Word::NIL, HeapRootedWord::get))
}

fn dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.get(1))?;
        let result = stream_source(ctx, arguments.first()).and_then(|mut source| {
            let (options, readtable) = dynamic_read_options(ctx, runtime)?;
            options.set_open_backquotes(None);
            let table = readtable_from_word(readtable.get())?;
            match macro_entry(ctx, table, ch)? {
                MacroEntry::Dispatch(table) => read_user_dispatch(ctx, runtime, &mut source, table),
                MacroEntry::Standard('#') => {
                    let mut labels = ReaderLabels::new();
                    read_sharp(ctx, runtime, &mut source, &options, &readtable, &mut labels)
                        .map(|datum| datum.map(|datum| datum.word))
                }
                MacroEntry::Standard(_) | MacroEntry::Function(_) | MacroEntry::None => {
                    Err(ReadError::NotDispatchMacro(ch))
                }
            }
        });
        finish(ctx, values, arguments.first(), result)
    })
}
