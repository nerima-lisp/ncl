//! `*FEATURES*` and the functions that describe the implementation and host.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, MultipleValues, ObjectError, Package,
    Runtime as ObjectRuntime, RustBuiltin, ThreadContext, Word, make_cons, make_string,
    set_symbol_special, set_symbol_value, with_rooted_slice,
};

const IMPLEMENTATION_TYPE: &str = "NCL";

const fn machine_name() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "X86-64"
    } else {
        "ARM64"
    }
}

#[cfg(target_pointer_width = "64")]
const REGISTER_SIZE_FEATURE: &str = "64-BIT";
#[cfg(target_pointer_width = "32")]
const REGISTER_SIZE_FEATURE: &str = "32-BIT";

#[cfg(target_endian = "little")]
const ENDIANNESS_FEATURE: &str = "LITTLE-ENDIAN";
#[cfg(target_endian = "big")]
const ENDIANNESS_FEATURE: &str = "BIG-ENDIAN";

const fn software_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

const fn software_feature() -> &'static str {
    if cfg!(target_os = "macos") {
        "DARWIN"
    } else {
        "LINUX"
    }
}

fn string_result(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    text: &str,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let string = make_string(ctx, object, &text.chars().collect::<Vec<_>>())?;
    values.set(&[string]);
    Ok(string)
}

fn implementation_type(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_result(ctx, object, IMPLEMENTATION_TYPE, values)
}

fn implementation_version(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_result(ctx, object, env!("CARGO_PKG_VERSION"), values)
}

fn machine_type(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_result(ctx, object, machine_name(), values)
}

fn software_type(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    string_result(ctx, object, software_name(), values)
}

/// For the host facts CLHS allows to be unknown.
#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin callbacks require the Result<Word, ObjectError> signature."
)]
fn unknown(
    _ctx: &mut ThreadContext,
    _object: &ObjectRuntime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    values.set(&[Word::NIL]);
    Ok(Word::NIL)
}

pub(super) fn register(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(&[]),
        convention: BuiltinConvention::Direct(Arity::exact(0)),
    };
    for (name, function) in [
        (
            "LISP-IMPLEMENTATION-TYPE",
            implementation_type as RustBuiltin,
        ),
        ("LISP-IMPLEMENTATION-VERSION", implementation_version),
        ("MACHINE-TYPE", machine_type),
        ("SOFTWARE-TYPE", software_type),
        ("MACHINE-VERSION", unknown),
        ("MACHINE-INSTANCE", unknown),
        ("SOFTWARE-VERSION", unknown),
        ("SHORT-SITE-NAME", unknown),
        ("LONG-SITE-NAME", unknown),
    ] {
        object.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, function),
        )?;
    }
    register_features(ctx, object)
}

/// Record the host's features in the object registry and as the value of
/// `*FEATURES*`, which `#+` and `#-` read.
fn register_features(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<(), ObjectError> {
    for feature in [
        IMPLEMENTATION_TYPE,
        "COMMON-LISP",
        "ANSI-CL",
        "UNIX",
        software_feature(),
        machine_name(),
        REGISTER_SIZE_FEATURE,
        ENDIANNESS_FEATURE,
    ] {
        object.add_feature(feature);
    }
    with_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
        let list = roots.first_mut().ok_or(ObjectError::Layout)?;
        for feature in object.features().iter().rev() {
            let keyword_package = object
                .find_package(ctx, "KEYWORD")
                .ok_or(ObjectError::Layout)?;
            let (keyword, _) = Package::from_word(keyword_package).intern(ctx, object, feature)?;
            *list = make_cons(ctx, object, keyword, *list)?;
        }
        let common_lisp = object
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::Layout)?;
        let (symbol, _) = Package::from_word(common_lisp).intern(ctx, object, "*FEATURES*")?;
        set_symbol_special(ctx, symbol, true)?;
        set_symbol_value(ctx, symbol, *list)
    })
}
