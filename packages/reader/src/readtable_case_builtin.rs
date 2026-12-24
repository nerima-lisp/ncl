use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, Scope, ThreadContext, Word, readtable_offset, with_heap_rooted_slice,
};
use ncl_readtables::Readtable;

use crate::ReadtableCase;
use crate::builtin_support::{pending_member_type_error, signal_reader_error};

const TABLE: Parameter = Parameter {
    name: BuiltinName::new("READTABLE"),
    ty: ParameterType::Any,
};
const VALUE: Parameter = Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
};
const GETTER_ARGS: &[Parameter] = &[TABLE];
const SETTER_ARGS: &[Parameter] = &[TABLE, VALUE];
const GETTER: ncl_object::RustBuiltin = getter;
const SETTER: ncl_object::RustBuiltin = setter;
type Mode = (ReadtableCase, &'static str, i64);
const MODES: [Mode; 4] = [
    (ReadtableCase::Upcase, "UPCASE", 0),
    (ReadtableCase::Downcase, "DOWNCASE", 1),
    (ReadtableCase::Preserve, "PRESERVE", 2),
    (ReadtableCase::Invert, "INVERT", 3),
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    [
        (
            BuiltinPackage::CommonLisp,
            "READTABLE-CASE",
            GETTER_ARGS,
            GETTER,
        ),
        (
            BuiltinPackage::NclExt,
            "READTABLE-CASE-SET",
            SETTER_ARGS,
            SETTER,
        ),
    ]
    .into_iter()
    .try_for_each(|(package, name, parameters, function)| {
        runtime
            .register_builtin(
                ctx,
                BuiltinIdentifier::new(package, BuiltinName::new(name)),
                BuiltinImplementation::adapted(
                    Builtin {
                        lambda_list: LambdaList::with_optional(parameters, &[]),
                        convention: BuiltinConvention::Adapted,
                    },
                    function,
                    |args| Ok(args.as_slice().to_vec()),
                ),
            )
            .map(|_| ())
    })
}

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    scope
        .intern(runtime, "KEYWORD", name)
        .map(|word| scope.get(word).as_word())
}

fn getter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(0).and_then(|table| {
        if !crate::readtablep(ctx, table) {
            return crate::copy_readtable_builtin::type_error(ctx, runtime, table);
        }
        crate::Readtable::from_object(Readtable::from_word(table))
            .case_mode(ctx)
            .map_err(|_| ObjectError::Layout)
            .and_then(|case| {
                MODES
                    .iter()
                    .find(|(mode, _, _)| *mode == case)
                    .map(|(_, name, _)| *name)
                    .ok_or(ObjectError::Layout)
            })
            .and_then(|name| keyword(ctx, runtime, name))
    })
}

fn store_case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    table: &HeapRootedWord,
    value: &HeapRootedWord,
    modes: &[Mode],
) -> Result<Word, ObjectError> {
    let Some(((_, name, mode), rest)) = modes.split_first() else {
        let names = MODES.map(|(_, name, _)| name);
        pending_member_type_error(ctx, runtime, value.get(), "KEYWORD", &names)
            .or_else(|error| signal_reader_error(ctx, &error, Word::NIL).map(|_| ()))?;
        return Err(ObjectError::TypeError);
    };
    if keyword(ctx, runtime, name)? != value.get() {
        return store_case(ctx, runtime, table, value, rest);
    }
    ctx.write_object_slot(table.get(), readtable_offset::CASE, Word::fixnum(*mode))
        .map(|()| value.get())
}

fn setter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        arguments
            .first()
            .zip(arguments.get(1))
            .ok_or(ObjectError::Layout)
            .and_then(|(table, value)| {
                if !crate::readtablep(ctx, table.get()) {
                    return crate::copy_readtable_builtin::type_error(ctx, runtime, table.get());
                }
                store_case(ctx, runtime, table, value, &MODES)
            })
    })
}
