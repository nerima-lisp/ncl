//! `*MODULES*`, `PROVIDE`, and `REQUIRE`.

use ncl_compiler_front::form::word_string;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, ObjectRef, Package,
    Parameter, ParameterType, Runtime as ObjectRuntime, ThreadContext, Word, car, cdr,
    classify_object, make_cons, make_string, set_symbol_special, set_symbol_value, symbol_value,
    with_rooted_slice,
};

use super::{FileLoadOptions, file_with_options, finish_file_load};
use crate::file_environment::signal::string_designator;
use crate::{Evaluation, evaluator::EvaluatorAccess};

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const MODULE_NAME: &[Parameter] = &[parameter("MODULE-NAME")];
const PATHNAME_LIST: &[Parameter] = &[parameter("PATHNAME-LIST")];

pub(super) fn register(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<(), ObjectError> {
    let symbol = modules_symbol(ctx, object)?;
    set_symbol_special(ctx, symbol, true)?;
    set_symbol_value(ctx, symbol, Word::NIL)?;
    let identifier =
        |name| BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    object.register_builtin(
        ctx,
        identifier("PROVIDE"),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::fixed(MODULE_NAME),
                convention: BuiltinConvention::Adapted,
            },
            provide,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    object.register_builtin(
        ctx,
        identifier("REQUIRE"),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(MODULE_NAME, PATHNAME_LIST),
                convention: BuiltinConvention::Adapted,
            },
            require,
            |args| Ok(args.as_slice().to_vec()),
        )
        .with_nested_evaluation(),
    )?;
    Ok(())
}

fn modules_symbol(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<Word, ObjectError> {
    let common_lisp = object
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    Ok(Package::from_word(common_lisp)
        .intern(ctx, object, "*MODULES*")?
        .0)
}

/// Whether `*MODULES*` holds a string `STRING=` to `name`.
fn is_provided(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    name: &str,
) -> Result<bool, ObjectError> {
    let symbol = modules_symbol(ctx, object)?;
    let mut cursor = symbol_value(ctx, symbol)?;
    while cursor != Word::NIL {
        let module = car(ctx, cursor)?;
        if matches!(classify_object(ctx, module), ObjectRef::String(_))
            && word_string(ctx, module).map_err(|_| ObjectError::TypeError)? == name
        {
            return Ok(true);
        }
        cursor = cdr(ctx, cursor)?;
    }
    Ok(false)
}

fn provide(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = string_designator(ctx, object, args.required(0)?)?;
    if !is_provided(ctx, object, &name)? {
        let module = make_string(ctx, object, &name.chars().collect::<Vec<_>>())?;
        with_rooted_slice(ctx, &[module], |ctx, roots| {
            let symbol = modules_symbol(ctx, object)?;
            let modules = symbol_value(ctx, symbol)?;
            let module = *roots.first().ok_or(ObjectError::Layout)?;
            let modules = make_cons(ctx, object, module, modules)?;
            let symbol = modules_symbol(ctx, object)?;
            set_symbol_value(ctx, symbol, modules)
        })?;
    }
    values.set(&[Word::TRUE]);
    Ok(Word::TRUE)
}

fn require(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let pathnames = args.get(1).unwrap_or(Word::NIL);
    let pathnames = HeapRootedWord::new(ctx, pathnames)?;
    let name = string_designator(ctx, object, args.required(0)?)?;
    if !is_provided(ctx, object, &name)? {
        load_module(ctx, object, &name, &pathnames)?;
    }
    values.set(&[Word::NIL]);
    Ok(Word::NIL)
}

fn load_module(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    name: &str,
    pathnames: &HeapRootedWord,
) -> Result<(), ObjectError> {
    if pathnames.get() == Word::NIL {
        crate::native_error::signal_native_load_error(
            ctx,
            object,
            &format!("no way to load the module {name}"),
        )?;
        return Err(ObjectError::TypeError);
    }
    let Some(access) = ctx.evaluator_access::<EvaluatorAccess>() else {
        return Err(ObjectError::Layout);
    };
    let cursor = HeapRootedWord::new(ctx, pathnames.get())?;
    loop {
        let is_list = matches!(classify_object(ctx, cursor.get()), ObjectRef::Cons(_));
        let designator = if is_list {
            car(ctx, cursor.get())?
        } else {
            cursor.get()
        };
        if designator == Word::NIL {
            break;
        }
        let pathname = HeapRootedWord::new(ctx, designator)?;
        let path = ncl_lib_pathnames::resolve_pathname(ctx, object, pathname.get())?;
        let mut evaluation = Evaluation {
            context: ctx,
            access: &access,
        };
        let loaded = file_with_options(&mut evaluation, &path, FileLoadOptions::default());
        let mut values = MultipleValues::new();
        finish_file_load(
            evaluation.context,
            object,
            &access.evaluator,
            &pathname,
            true,
            &mut values,
            loaded,
        )?;
        if !is_list {
            break;
        }
        cursor.set(cdr(ctx, cursor.get())?);
    }
    Ok(())
}
