use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, MultipleValues, ObjectError, Package, Parameter, ParameterType,
    Runtime, ThreadContext, Word, readtable_offset, with_heap_rooted_slice, with_root,
};
use ncl_readtables::Readtable;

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
const MODES: [(&str, i64); 4] = [
    ("UPCASE", 0),
    ("DOWNCASE", 1),
    ("PRESERVE", 2),
    ("INVERT", 3),
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for (package, name, parameters, function) in [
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
    ] {
        runtime.register_builtin(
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
        )?;
    }
    Ok(())
}

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let mut package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    with_root(ctx, &mut package, |ctx, package| {
        Package::from_word(package.get())
            .intern(ctx, runtime, name)
            .map(|(word, _)| word)
    })
}

fn getter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let table = args.required(0)?;
    if !crate::readtablep(ctx, table) {
        return crate::copy_readtable_builtin::type_error(ctx, runtime, table);
    }
    let mode = crate::Readtable::from_object(Readtable::from_word(table))
        .case_mode(ctx)
        .map_err(|_| ObjectError::Layout)?;
    let name = match mode {
        crate::ReadtableCase::Upcase => "UPCASE",
        crate::ReadtableCase::Downcase => "DOWNCASE",
        crate::ReadtableCase::Preserve => "PRESERVE",
        crate::ReadtableCase::Invert => "INVERT",
    };
    keyword(ctx, runtime, name)
}

fn setter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, args| {
        let [table, value] = args else {
            return Err(ObjectError::Layout);
        };
        if !crate::readtablep(ctx, table.get()) {
            return crate::copy_readtable_builtin::type_error(ctx, runtime, table.get());
        }
        for (name, mode) in MODES {
            if keyword(ctx, runtime, name)? == value.get() {
                ctx.write_object_slot(table.get(), readtable_offset::CASE, Word::fixnum(mode))?;
                return Ok(value.get());
            }
        }
        Err(ObjectError::TypeError)
    })
}
