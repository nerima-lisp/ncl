//! The first-use evaluation of the `NCL-GRAY` definitions.

use ncl_object::{
    HeapRootedWord, ObjectError, Package, Runtime as ObjectRuntime, ThreadContext, Word, make_cons,
};
use ncl_packages::PackageListOperations;
use ncl_reader::standard_readtable;

use super::source_forms_with_mode;
use crate::evalwhen::TopLevelMode;
use crate::{Runtime, RuntimeError, RuntimeOptions};

const DEFINITIONS: &str = include_str!("../../../lib/streams/lisp/gray.lisp");

/// Evaluate the definitions without the caller's package, reader variables, pass runner, or
/// pass diagnostics.
pub(super) fn load(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    runtime: &mut Runtime,
) -> Result<(), ObjectError> {
    let options = runtime.options;
    runtime.options = RuntimeOptions {
        opt_diagnostics: false,
        ..options
    };
    let pass_runner = runtime.pass_runner.take();
    let loaded = evaluate(runtime);
    runtime.pass_runner = pass_runner;
    runtime.options = options;
    loaded.map_err(|error| {
        crate::native_error::runtime_error_to_object_error(
            ctx,
            object,
            error,
            runtime.pending_undefined_function_condition(),
        )
    })
}

/// Evaluate the definitions inside `NCL-GRAY`, which uses `COMMON-LISP` only meanwhile.
///
/// Every operation on the symbols of `NCL-GRAY` evaluates the definitions first, so that package
/// is as boot left it. `COMMON-LISP-USER` may hold the user's shadowing symbols by now.
fn evaluate(runtime: &mut Runtime) -> Result<(), RuntimeError> {
    let gray = package(&runtime.context, &runtime.object, "NCL-GRAY")?;
    let common_lisp = package(&runtime.context, &runtime.object, "COMMON-LISP")?;
    Package::from_word(gray.get()).use_package(
        &mut runtime.context,
        &runtime.object,
        common_lisp.get(),
    )?;
    let evaluated = evaluate_in_package(runtime, &gray);
    let restored =
        Package::from_word(gray.get()).unuse_package(&mut runtime.context, common_lisp.get());
    evaluated?;
    restored?;
    Ok(())
}

fn evaluate_in_package(
    runtime: &mut Runtime,
    package: &HeapRootedWord,
) -> Result<(), RuntimeError> {
    bind_reader_variables(&mut runtime.context, &runtime.object, package)?;
    let evaluated = source_forms_with_mode(runtime, DEFINITIONS, TopLevelMode::Execute);
    let restored = runtime.context.leave_progv();
    evaluated?;
    restored?;
    Ok(())
}

fn bind_reader_variables(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    package: &HeapRootedWord,
) -> Result<(), RuntimeError> {
    let readtable = standard_readtable(ctx, object)?.object().as_word();
    let bindings = [
        ("*READTABLE*", HeapRootedWord::new(ctx, readtable)?),
        ("*PACKAGE*", HeapRootedWord::new(ctx, package.get())?),
        ("*READ-BASE*", HeapRootedWord::new(ctx, Word::fixnum(10))?),
        (
            "*READ-DEFAULT-FLOAT-FORMAT*",
            common_lisp_symbol(ctx, object, "SINGLE-FLOAT")?,
        ),
        ("*READ-SUPPRESS*", HeapRootedWord::new(ctx, Word::NIL)?),
    ];
    let variables = HeapRootedWord::new(ctx, Word::NIL)?;
    let values = HeapRootedWord::new(ctx, Word::NIL)?;
    for (name, value) in &bindings {
        let variable = common_lisp_symbol(ctx, object, name)?;
        variables.set(make_cons(ctx, object, variable.get(), variables.get())?);
        values.set(make_cons(ctx, object, value.get(), values.get())?);
    }
    ctx.enter_progv(variables.get(), values.get())?;
    Ok(())
}

fn package(
    ctx: &ThreadContext,
    object: &ObjectRuntime,
    name: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let package = object.find_package(ctx, name).ok_or(ObjectError::Layout)?;
    HeapRootedWord::new(ctx, package)
}

fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    name: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let common_lisp = package(ctx, object, "COMMON-LISP")?;
    let (symbol, _) = Package::from_word(common_lisp.get()).intern(ctx, object, name)?;
    HeapRootedWord::new(ctx, symbol)
}

#[cfg(test)]
#[path = "tests_gray.rs"]
mod tests;
