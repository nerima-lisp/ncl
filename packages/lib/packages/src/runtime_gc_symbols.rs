use super::{BuiltinName, BuiltinPackage, ObjectError, Package, Runtime, ThreadContext};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, LambdaList,
    MultipleValues, Parameter, ParameterType, Word, make_string, with_root,
};
use ncl_packages::PackageOperations;

const SB_EXT_SYMBOLS: &[&str] = &[
    "*AFTER-GC-HOOKS*",
    "*GC-REAL-TIME*",
    "*GC-RUN-TIME*",
    "CANCEL-FINALIZATION",
    "FINALIZE",
    "GC",
    "GENERATION-BYTES-ALLOCATED",
    "HASH-TABLE-WEAKNESS",
    "MAKE-WEAK-POINTER",
    "MAKE-WEAK-VECTOR",
    "WEAK-POINTER",
    "WEAK-POINTER-P",
    "WEAK-POINTER-VALUE",
    "WEAK-VECTOR-P",
];
const NCL_GC_EXTERNAL_SYMBOLS: &[&str] = &["BYTES-CONSED-SINCE-GC", "GC-COUNT"];

fn gc_compat(
    ctx: &mut ThreadContext,
    _: &Runtime,
    _: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    ctx.collect(true)?;
    values.clear();
    Ok(Word::NIL)
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the builtin adapter has a fallible signature"
)]
fn gc_args(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    Ok(args.as_slice().to_vec())
}

fn register_gc_compat(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(
            &[],
            Parameter {
                name: BuiltinName::new("OPTIONS"),
                ty: ParameterType::Any,
            },
        ),
        convention: BuiltinConvention::Adapted,
    };
    let mut function = runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("GC")),
            BuiltinImplementation::adapted(descriptor, gc_compat, gc_args),
        )?
        .as_word();
    with_root(ctx, &mut function, |ctx, function| {
        let package = runtime.ensure_package(ctx, "COMMON-LISP-USER")?;
        let (symbol, _) = Package::from_word(package).intern(ctx, runtime, "GC")?;
        ctx.write_object_slot(symbol, ncl_object::symbol_offset::FUNCTION, *function)?;
        runtime.define_function(ctx, "COMMON-LISP-USER", "GC", *function)
    })
}

/// Export NCL-GC counters and register the NCL-GC symbols that are also visible from SB-EXT.
///
/// Call after `ncl_object::register` has installed the NCL-GC symbols.
///
/// # Errors
/// Returns an object error when symbol lookup, package export, import, or function registration
/// fails.
pub fn register_gc_sb_ext_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let mut source_package = runtime.ensure_package(ctx, BuiltinPackage::NclGc.as_str())?;
    with_root(ctx, &mut source_package, |ctx, source_package| {
        for &name in NCL_GC_EXTERNAL_SYMBOLS {
            let mut name_word = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
            with_root(ctx, &mut name_word, |ctx, name_word| {
                if !Package::from_word(*source_package).export(ctx, runtime, *name_word)? {
                    return Err(ObjectError::Layout);
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    for &name in SB_EXT_SYMBOLS {
        crate::register_sb_symbol(
            ctx,
            runtime,
            BuiltinPackage::NclGc,
            BuiltinPackage::SbExt,
            BuiltinName::new(name),
            true,
        )?;
    }
    Ok(())
}

/// Register package operations and the NCL-GC symbols exposed through SB-EXT.
///
/// The aliases are installed when object registration provided the source GC symbol.
///
/// # Errors
/// Returns an object error if package or symbol registration fails.
pub fn register_with_gc_sb_ext_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    super::register(runtime, ctx)?;
    if runtime
        .function(ctx, BuiltinPackage::NclGc.as_str(), "GC")
        .is_some()
    {
        register_gc_compat(ctx, runtime)?;
        register_gc_sb_ext_symbols(ctx, runtime)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "runtime_gc_symbols_tests.rs"]
mod tests;
