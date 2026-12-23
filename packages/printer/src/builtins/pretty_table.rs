//! Registration table of the pretty printer, its dispatch table and `WRITE`.

use ncl_object::{
    Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, ObjectError, Parameter, ParameterType, Runtime, RustBuiltin,
    ThreadContext,
};

use super::print_arguments;
use crate::{dispatch, pretty};

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const BLOCK_PARAMETERS: &[Parameter] = &[
    parameter("STREAM"),
    parameter("OBJECT"),
    parameter("PREFIX"),
    parameter("PER-LINE-PREFIX"),
    parameter("SUFFIX"),
    parameter("FUNCTION"),
];
const LIST_REQUIRED: &[Parameter] = &[parameter("STREAM"), parameter("LIST")];
const LIST_OPTIONAL: &[Parameter] = &[
    parameter("COLON-P"),
    parameter("AT-SIGN-P"),
    parameter("TABSIZE"),
];

/// The builtins of the pretty printer and its dispatch table.
pub(super) fn pretty_builtin(
    package: &str,
    name: &str,
) -> Option<(BuiltinIdentifier, LambdaList, RustBuiltin)> {
    let (name, lambda_list, function): (&'static str, LambdaList, RustBuiltin) = match name {
        "COPY-PPRINT-DISPATCH" => (
            "COPY-PPRINT-DISPATCH",
            LambdaList::with_optional(&[], const { &[parameter("TABLE")] }),
            dispatch::copy_builtin,
        ),
        "PPRINT-DISPATCH" => (
            "PPRINT-DISPATCH",
            LambdaList::with_optional(
                const { &[parameter("OBJECT")] },
                const { &[parameter("TABLE")] },
            ),
            dispatch::lookup_builtin,
        ),
        "SET-PPRINT-DISPATCH" => (
            "SET-PPRINT-DISPATCH",
            LambdaList::with_optional(
                const { &[parameter("TYPE-SPECIFIER"), parameter("FUNCTION")] },
                const { &[parameter("PRIORITY"), parameter("TABLE")] },
            ),
            dispatch::set_builtin,
        ),
        "PPRINT" => (
            "PPRINT",
            LambdaList::with_optional(
                const { &[parameter("OBJECT")] },
                const { &[parameter("STREAM")] },
            ),
            pretty::pprint,
        ),
        "PPRINT-FILL" => (
            "PPRINT-FILL",
            LambdaList::with_optional(LIST_REQUIRED, LIST_OPTIONAL.split_at(2).0),
            pretty::pprint_fill,
        ),
        "PPRINT-LINEAR" => (
            "PPRINT-LINEAR",
            LambdaList::with_optional(LIST_REQUIRED, LIST_OPTIONAL.split_at(2).0),
            pretty::pprint_linear,
        ),
        "PPRINT-TABULAR" => (
            "PPRINT-TABULAR",
            LambdaList::with_optional(LIST_REQUIRED, LIST_OPTIONAL),
            pretty::pprint_tabular,
        ),
        "PPRINT-NEWLINE" => (
            "PPRINT-NEWLINE",
            LambdaList::with_optional(
                const { &[parameter("KIND")] },
                const { &[parameter("STREAM")] },
            ),
            pretty::pprint_newline,
        ),
        "PPRINT-INDENT" => (
            "PPRINT-INDENT",
            LambdaList::with_optional(
                const { &[parameter("RELATIVE-TO"), parameter("N")] },
                const { &[parameter("STREAM")] },
            ),
            pretty::pprint_indent,
        ),
        "PPRINT-TAB" => (
            "PPRINT-TAB",
            LambdaList::with_optional(
                const { &[parameter("KIND"), parameter("COLNUM"), parameter("COLINC")] },
                const { &[parameter("STREAM")] },
            ),
            pretty::pprint_tab,
        ),
        _ => return internal_builtin(name).map(|entry| identified(package, entry)), // check-added-lines: allow(wildcard) the other names are internal or unknown
    };
    Some(identified(package, (name, lambda_list, function)))
}

type Entry = (&'static str, LambdaList, RustBuiltin);

/// The `NCL-EXT` builtins the macros and `PPRINT-DISPATCH` call.
fn internal_builtin(name: &str) -> Option<Entry> {
    Some(match name {
        "%PPRINT-LOGICAL-BLOCK" => (
            "%PPRINT-LOGICAL-BLOCK",
            LambdaList::fixed(BLOCK_PARAMETERS),
            pretty::logical_block_builtin,
        ),
        "%PPRINT-DEFAULT" => (
            "%PPRINT-DEFAULT",
            LambdaList::fixed(const { &[parameter("STREAM"), parameter("OBJECT")] }),
            crate::builtins::default_dispatch_builtin,
        ),
        "%PPRINT-POP" => ("%PPRINT-POP", LambdaList::fixed(&[]), pretty::pop_builtin),
        "%PPRINT-EXHAUSTED-P" => (
            "%PPRINT-EXHAUSTED-P",
            LambdaList::fixed(&[]),
            pretty::exhausted_builtin,
        ),
        "%WRITE" => (
            "%WRITE",
            LambdaList::with_rest(const { &[parameter("OBJECT")] }, parameter("OPTIONS")),
            crate::to_string::write_builtin,
        ),
        _ => return None, // check-added-lines: allow(wildcard) not a pretty printer name
    })
}

fn identified(
    package: &str,
    (name, lambda_list, function): Entry,
) -> (BuiltinIdentifier, LambdaList, RustBuiltin) {
    let package = if package == "COMMON-LISP" {
        BuiltinPackage::CommonLisp
    } else {
        BuiltinPackage::NclExt
    };
    (
        BuiltinIdentifier::new(package, BuiltinName::new(name)),
        lambda_list,
        function,
    )
}

pub(super) fn register_adapted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    identifier: BuiltinIdentifier,
    lambda_list: LambdaList,
    function: RustBuiltin,
) -> Result<(), ObjectError> {
    runtime.register_builtin(
        ctx,
        identifier,
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list,
                convention: BuiltinConvention::Adapted,
            },
            function,
            print_arguments,
        ),
    )?;
    Ok(())
}
