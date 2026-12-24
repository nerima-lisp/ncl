//! `READTABLEP` and the macro character functions.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, RustBuiltin, ThreadContext, Word, with_heap_rooted_slice,
};

use crate::builtin_support::{
    character_argument, function_argument, readtable_argument, signal_reader_error,
    standard_readtable_argument,
};
use crate::macro_table::{
    MacroEntry, get_dispatch_macro_character, macro_entry, make_dispatch_macro_character,
    set_dispatch_macro_character, set_macro_character, set_syntax_from_char,
};
use crate::readtable::{
    CustomMacroKind, SyntaxKind, readtablep, standard_readtable_object, syntax_kind,
};
use crate::standard_macro_builtin::{dispatch_macro_function, standard_macro_function};

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const OBJECT: &[Parameter] = &[parameter("OBJECT")];
const CHAR: &[Parameter] = &[parameter("CHAR")];
const CHAR_FUNCTION: &[Parameter] = &[parameter("CHAR"), parameter("NEW-FUNCTION")];
const TO_FROM: &[Parameter] = &[parameter("TO-CHAR"), parameter("FROM-CHAR")];
const DISPATCH_SUB: &[Parameter] = &[parameter("DISP-CHAR"), parameter("SUB-CHAR")];
const DISPATCH_SUB_FUNCTION: &[Parameter] = &[
    parameter("DISP-CHAR"),
    parameter("SUB-CHAR"),
    parameter("NEW-FUNCTION"),
];
const READTABLE: &[Parameter] = &[parameter("READTABLE")];
const FLAG_READTABLE: &[Parameter] = &[parameter("NON-TERMINATING-P"), parameter("READTABLE")];
const TABLES: &[Parameter] = &[parameter("TO-READTABLE"), parameter("FROM-READTABLE")];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let builtins: [(&str, &[Parameter], &[Parameter], RustBuiltin); 7] = [
        ("READTABLEP", OBJECT, &[], readtablep_builtin),
        ("GET-MACRO-CHARACTER", CHAR, READTABLE, get_macro_builtin),
        (
            "SET-MACRO-CHARACTER",
            CHAR_FUNCTION,
            FLAG_READTABLE,
            set_macro_builtin,
        ),
        ("SET-SYNTAX-FROM-CHAR", TO_FROM, TABLES, set_syntax_builtin),
        (
            "MAKE-DISPATCH-MACRO-CHARACTER",
            CHAR,
            FLAG_READTABLE,
            make_dispatch_builtin,
        ),
        (
            "GET-DISPATCH-MACRO-CHARACTER",
            DISPATCH_SUB,
            READTABLE,
            get_dispatch_builtin,
        ),
        (
            "SET-DISPATCH-MACRO-CHARACTER",
            DISPATCH_SUB_FUNCTION,
            READTABLE,
            set_dispatch_builtin,
        ),
    ];
    for (name, required, optional, function) in builtins {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(required, optional),
                    convention: BuiltinConvention::Adapted,
                },
                function,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )?;
    }
    Ok(())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin requires a Result-returning callback even for a predicate that cannot fail."
)]
fn readtablep_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(truth(
        args.get(0).is_some_and(|object| readtablep(ctx, object)),
    ))
}

const fn truth(value: bool) -> Word {
    if value { Word::TRUE } else { Word::NIL }
}

fn termination(flag: Option<&HeapRootedWord>) -> CustomMacroKind {
    if flag.is_some_and(|flag| flag.get() != Word::NIL) {
        CustomMacroKind::NonTerminating
    } else {
        CustomMacroKind::Terminating
    }
}

fn get_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.first())?;
        let table = standard_readtable_argument(ctx, runtime, arguments.get(1))?;
        let found = macro_entry(ctx, table, ch)
            .and_then(|entry| syntax_kind(ctx, table, ch).map(|kind| (entry, kind)));
        let (entry, kind) = match found {
            Ok(found) => found,
            Err(error) => return signal_reader_error(ctx, &error, Word::NIL),
        };
        let non_terminating = matches!(
            kind,
            SyntaxKind::NonTerminatingMacro
                | SyntaxKind::CustomMacro(CustomMacroKind::NonTerminating)
        );
        let function = match entry {
            MacroEntry::Standard(origin) => standard_macro_function(ctx, runtime, origin)?,
            MacroEntry::Function(function) => function,
            MacroEntry::Dispatch(_) => dispatch_macro_function(ctx, runtime)?,
            MacroEntry::None => Word::NIL,
        };
        values.set(&[function, truth(non_terminating)]);
        Ok(function)
    })
}

fn set_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.first())?;
        let function = function_argument(ctx, runtime, arguments.get(1))?;
        let table = readtable_argument(ctx, runtime, arguments.get(3))?;
        let kind = termination(arguments.get(2));
        set_macro_character(ctx, runtime, table, ch, Some(function), kind).map_or_else(
            |error| signal_reader_error(ctx, &error, Word::NIL),
            |()| Ok(Word::TRUE),
        )
    })
}

fn set_syntax_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let to = character_argument(ctx, runtime, arguments.first())?;
        let from = character_argument(ctx, runtime, arguments.get(1))?;
        let from_table = match arguments.get(3) {
            Some(table) => standard_readtable_argument(ctx, runtime, Some(table))?,
            None => standard_readtable_object(ctx, runtime)?,
        };
        let from_table = HeapRootedWord::new(ctx, from_table.object().as_word())?;
        let to_table = readtable_argument(ctx, runtime, arguments.get(2))?;
        let from_table = crate::Readtable::from_word(from_table.get());
        set_syntax_from_char(ctx, runtime, to, from, to_table, from_table).map_or_else(
            |error| signal_reader_error(ctx, &error, Word::NIL),
            |()| Ok(Word::TRUE),
        )
    })
}

fn make_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.first())?;
        let table = readtable_argument(ctx, runtime, arguments.get(2))?;
        let kind = termination(arguments.get(1));
        make_dispatch_macro_character(ctx, runtime, table, ch, kind).map_or_else(
            |error| signal_reader_error(ctx, &error, Word::NIL),
            |()| Ok(Word::TRUE),
        )
    })
}

fn get_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.first())?;
        let sub = character_argument(ctx, runtime, arguments.get(1))?;
        let table = standard_readtable_argument(ctx, runtime, arguments.get(2))?;
        get_dispatch_macro_character(ctx, table, ch, sub).map_or_else(
            |error| signal_reader_error(ctx, &error, Word::NIL),
            |function| Ok(function.unwrap_or(Word::NIL)),
        )
    })
}

fn set_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let ch = character_argument(ctx, runtime, arguments.first())?;
        let sub = character_argument(ctx, runtime, arguments.get(1))?;
        let function = function_argument(ctx, runtime, arguments.get(2))?;
        let table = readtable_argument(ctx, runtime, arguments.get(3))?;
        set_dispatch_macro_character(ctx, runtime, table, ch, sub, function).map_or_else(
            |error| signal_reader_error(ctx, &error, Word::NIL),
            |()| Ok(Word::TRUE),
        )
    })
}
