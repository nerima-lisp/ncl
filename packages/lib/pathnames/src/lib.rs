//! Builtin registration for host pathnames and file operations.

use ncl_object::{
    Arity, Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, ObjectError, Package, Parameter, ParameterType, Runtime, Scope,
    ThreadContext, Word, make_string, set_symbol_special, set_symbol_value, with_root,
};

mod accessors;
mod components;
mod designator;
/// Typed failures from pathname and file operations.
pub mod error;
mod file_operations;
mod filesystem;
mod keywords;
mod logical;
mod named_file;
mod parse_namestring;
mod pathname;
mod wild_operations;

use accessors::{
    directory_namestring_builtin, file_namestring_builtin, host_namestring_builtin,
    pathname_device_builtin, pathname_directory_builtin, pathname_host_builtin,
    pathname_name_builtin, pathname_type_builtin,
};
pub use error::PathnameError;
use filesystem::{
    delete_empty_directory_builtin, delete_file_builtin, directory_builtin,
    file_write_date_builtin, probe_file_builtin, truename_builtin,
};
pub use named_file::opened_file;
use pathname::{
    compile_file_pathname_builtin, make_pathname_builtin, merge_pathnames_builtin,
    pathname_builtin, pathname_version_builtin, pathnamep_builtin, user_homedir_pathname_builtin,
    with_trailing_separator,
};
pub use pathname::{from_host_path, namestring_builtin, path_from_word, resolve_pathname};

const ONE_PATH: &[Parameter] = &[Parameter {
    name: BuiltinName::new("PATHSPEC"),
    ty: ParameterType::Any,
}];
const TWO_PATHS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("PATHSPEC"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("DEFAULTS"),
        ty: ParameterType::Any,
    },
];
const OPTIONS: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};
const HOST: &[Parameter] = &[Parameter {
    name: BuiltinName::new("HOST"),
    ty: ParameterType::Any,
}];

/// Register the host pathname class, variables, and startup file operations.
///
/// # Errors
///
/// Returns an error if the current directory or runtime objects cannot be initialized.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    register_pathname_class(ctx, runtime)?;
    let cwd = std::env::current_dir().map_err(|_| ObjectError::Layout)?;
    let cwd = with_trailing_separator(cwd);
    let defaults = from_host_path(ctx, runtime, &cwd)?;
    let mut defaults = defaults;
    with_root(ctx, &mut defaults, |ctx, defaults| {
        let common_lisp = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::Layout)?;
        let mut common_lisp = common_lisp;
        with_root(ctx, &mut common_lisp, |ctx, common_lisp| {
            for (name, value) in [
                ("*DEFAULT-PATHNAME-DEFAULTS*", defaults.get()),
                ("*LOAD-PATHNAME*", Word::NIL),
                ("*COMPILE-FILE-PATHNAME*", Word::NIL),
            ] {
                let (symbol, _) =
                    Package::from_word(common_lisp.get()).intern(ctx, runtime, name)?;
                set_symbol_special(ctx, symbol, true)?;
                set_symbol_value(ctx, symbol, value)?;
            }
            Ok(())
        })
    })?;

    for (name, arity, callback) in [
        ("PATHNAME", 1, pathname_builtin as ncl_object::RustBuiltin),
        ("PATHNAMEP", 1, pathnamep_builtin),
        ("PATHNAME-VERSION", 1, pathname_version_builtin),
        ("NAMESTRING", 1, namestring_builtin),
        ("HOST-NAMESTRING", 1, host_namestring_builtin),
        ("DIRECTORY-NAMESTRING", 1, directory_namestring_builtin),
        ("FILE-NAMESTRING", 1, file_namestring_builtin),
        ("COMPILE-FILE-PATHNAME", 1, compile_file_pathname_builtin),
        ("PROBE-FILE", 1, probe_file_builtin),
        ("TRUENAME", 1, truename_builtin),
        ("DELETE-FILE", 1, delete_file_builtin),
        ("FILE-WRITE-DATE", 1, file_write_date_builtin),
    ] {
        register_fixed(ctx, runtime, name, arity, callback)?;
    }
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::NclExt,
                BuiltinName::new("DELETE-EMPTY-DIRECTORY"),
            ),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(ONE_PATH),
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                },
                delete_empty_directory_builtin,
            ),
        )
        .map(|_| ())?;
    for (name, lambda_list, callback) in [
        (
            "MERGE-PATHNAMES",
            LambdaList::with_optional(ONE_PATH, &[OPTIONS, OPTIONS]),
            merge_pathnames_builtin as ncl_object::RustBuiltin,
        ),
        (
            "MAKE-PATHNAME",
            LambdaList::with_rest(&[], OPTIONS),
            make_pathname_builtin,
        ),
        (
            "PARSE-NAMESTRING",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            parse_namestring::parse_namestring_builtin,
        ),
        (
            "DIRECTORY",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            directory_builtin,
        ),
        (
            "PATHNAME-HOST",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            pathname_host_builtin,
        ),
        (
            "PATHNAME-DEVICE",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            pathname_device_builtin,
        ),
        (
            "PATHNAME-DIRECTORY",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            pathname_directory_builtin,
        ),
        (
            "PATHNAME-NAME",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            pathname_name_builtin,
        ),
        (
            "PATHNAME-TYPE",
            LambdaList::with_rest(ONE_PATH, OPTIONS),
            pathname_type_builtin,
        ),
    ] {
        register_variable(ctx, runtime, name, lambda_list, callback)?;
    }
    register_user_homedir_pathname(ctx, runtime)?;
    logical::register(ctx, runtime)?;
    file_operations::register(ctx, runtime)?;
    wild_operations::register(ctx, runtime)?;
    Ok(())
}

fn register_user_homedir_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("USER-HOMEDIR-PATHNAME"),
            ),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(&[], HOST),
                    convention: BuiltinConvention::Adapted,
                },
                user_homedir_pathname_builtin,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )
        .map(|_| ())
}

fn register_pathname_class(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let class_name = make_string(
        scope.context_mut(),
        runtime,
        &"PATHNAME".chars().collect::<Vec<_>>(),
    )?;
    let class_name = scope.root::<Word>(ncl_object::Local::from_word(class_name));
    let package = runtime.ensure_package(scope.context_mut(), "COMMON-LISP")?;
    let package = scope.root::<Word>(ncl_object::Local::from_word(package));
    let (slot, _) = Package::from_word(scope.get(package).as_word()).intern(
        scope.context_mut(),
        runtime,
        "NAMESTRING",
    )?;
    let slot = scope.root::<Word>(ncl_object::Local::from_word(slot));
    let (version_slot, _) = Package::from_word(scope.get(package).as_word()).intern(
        scope.context_mut(),
        runtime,
        "VERSION",
    )?;
    let version_slot = scope.root::<Word>(ncl_object::Local::from_word(version_slot));
    let type_only_slot = scope.intern(runtime, "NCL-EXT", "%TYPE-ONLY")?;
    let slot_words = [slot, version_slot, type_only_slot]
        .map(|slot| ncl_object::Local::from_word(scope.get(slot).as_word()));
    let slot_handles = scope.root_many(&slot_words);
    let slots = scope.make_simple_vector(runtime, &slot_handles)?;
    let superclass = runtime
        .class(scope.context_mut(), "T")
        .ok_or(ObjectError::Layout)?;
    let superclass = scope.root::<Word>(ncl_object::Local::from_word(superclass));
    let class_name = scope.get(class_name).as_word();
    let superclass = scope.get(superclass).as_word();
    let slots = scope.get(slots).as_word();
    let class = ncl_clos::make_class(
        scope.context_mut(),
        runtime,
        class_name,
        superclass,
        slots,
        Word::fixnum(0),
    )?;
    runtime.define_class(scope.context_mut(), "PATHNAME", class)
}

fn register_fixed(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    arity: u8,
    callback: ncl_object::RustBuiltin,
) -> Result<(), ObjectError> {
    let parameters = match arity {
        1 => ONE_PATH,
        2 => TWO_PATHS,
        _ => return Err(ObjectError::Layout), // check-added-lines: allow(wildcard) only fixed unary and binary operations are registered
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(parameters),
                    convention: BuiltinConvention::Direct(Arity::exact(arity)),
                },
                callback,
            ),
        )
        .map(|_| ())
}

fn register_variable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    lambda_list: LambdaList,
    callback: ncl_object::RustBuiltin,
) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list,
                    convention: BuiltinConvention::Adapted,
                },
                callback,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )
        .map(|_| ())
}
