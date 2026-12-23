use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, ObjectRef, Parameter,
    ParameterType, Runtime, ThreadContext, Word, classify_object, with_heap_rooted_slice,
};
use ncl_readtables::Readtable as ObjectReadtable;

use crate::read_from_string_builtin::{
    live_special_value, pending_type_error, signal_reader_error,
};
use crate::{Readtable, readtablep, set_syntax_from_char, standard_readtable};

const REQUIRED: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("TO-CHAR"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("FROM-CHAR"),
        ty: ParameterType::Any,
    },
];
const OPTIONAL: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("TO-READTABLE"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("FROM-READTABLE"),
        ty: ParameterType::Any,
    },
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("SET-SYNTAX-FROM-CHAR"),
            ),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(REQUIRED, OPTIONAL),
                    convention: BuiltinConvention::Adapted,
                },
                set_syntax_builtin,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )
        .map(|_| ())
}

fn set_syntax_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        set_syntax_rooted(ctx, runtime, arguments)
    })
}

fn set_syntax_rooted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let to = character(ctx, runtime, arguments.first())?;
    let from = character(ctx, runtime, arguments.get(1))?;
    let to_table = match arguments.get(2) {
        Some(table) => table.get(),
        None => match live_special_value(ctx, runtime, "*READTABLE*") {
            Ok(table) => table.get(),
            Err(error) => return signal_reader_error(ctx, &error),
        },
    };
    let to_table = HeapRootedWord::new(ctx, to_table)?;
    require_readtable(ctx, runtime, to_table.get())?;
    let from_table = match arguments.get(3).map(HeapRootedWord::get) {
        Some(table) if table != Word::NIL => {
            require_readtable(ctx, runtime, table)?;
            Readtable::from_object(ObjectReadtable::from_word(table))
        }
        Some(_) | None => match standard_readtable(ctx, runtime) {
            Ok(table) => table,
            Err(error) => return signal_reader_error(ctx, &error),
        },
    };
    let to_table = Readtable::from_object(ObjectReadtable::from_word(to_table.get()));
    match set_syntax_from_char(ctx, to, from, to_table, from_table) {
        Ok(()) => Ok(Word::TRUE),
        Err(error) => signal_reader_error(ctx, &error),
    }
}

fn character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Option<&HeapRootedWord>,
) -> Result<char, ObjectError> {
    let word = argument.ok_or(ObjectError::Layout)?.get();
    if let ObjectRef::Character(code) = classify_object(ctx, word) {
        return char::from_u32(code).ok_or(ObjectError::Layout);
    }
    pending_type_error(ctx, runtime, word, "CHARACTER")?;
    Err(ObjectError::TypeError)
}

fn require_readtable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<(), ObjectError> {
    if readtablep(ctx, word) {
        return Ok(());
    }
    pending_type_error(ctx, runtime, word, "READTABLE")?;
    Err(ObjectError::TypeError)
}
