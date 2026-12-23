//! Registration of composite-stream, sequence, and control builtins.

use ncl_object::{
    Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, ObjectError, Parameter, Runtime, ThreadContext,
};

use crate::adapters::pass_arguments;
use crate::character::{
    broadcast_streams_adapter, clear_input_adapter, clear_output_adapter,
    concatenated_streams_adapter, echo_input_adapter, echo_output_adapter, force_output_adapter,
    listen_adapter, make_broadcast_adapter, make_concatenated_adapter, make_echo_adapter,
    make_synonym_adapter, make_two_way_adapter, read_sequence_adapter, synonym_symbol_adapter,
    two_way_input_adapter, two_way_output_adapter, write_sequence_adapter,
};
use crate::{ARGUMENTS_PARAMETER, STREAM_PARAMETERS, STRING_PARAMETER, STRING_PARAMETERS};

const STRING_PARAMETER_ONLY: &[Parameter] = &[STRING_PARAMETER];

/// Names of the composite, sequence, and control builtins, in registration order.
pub const EXTENDED_BUILTINS: &[&str] = &[
    "MAKE-BROADCAST-STREAM",
    "MAKE-CONCATENATED-STREAM",
    "MAKE-TWO-WAY-STREAM",
    "MAKE-ECHO-STREAM",
    "MAKE-SYNONYM-STREAM",
    "BROADCAST-STREAM-STREAMS",
    "CONCATENATED-STREAM-STREAMS",
    "TWO-WAY-STREAM-INPUT-STREAM",
    "TWO-WAY-STREAM-OUTPUT-STREAM",
    "ECHO-STREAM-INPUT-STREAM",
    "ECHO-STREAM-OUTPUT-STREAM",
    "SYNONYM-STREAM-SYMBOL",
    "READ-SEQUENCE",
    "WRITE-SEQUENCE",
    "LISTEN",
    "CLEAR-INPUT",
    "CLEAR-OUTPUT",
    "FORCE-OUTPUT",
];

pub fn register_extended_builtins(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> Result<(), ObjectError> {
    let variadic = LambdaList::with_rest(&[], ARGUMENTS_PARAMETER);
    let one = LambdaList::fixed(STREAM_PARAMETERS);
    let two = LambdaList::fixed(STRING_PARAMETERS);
    let optional = LambdaList::with_optional(&[], STREAM_PARAMETERS);
    let sequence = LambdaList::with_rest(STRING_PARAMETERS, ARGUMENTS_PARAMETER);
    let sequence_output = LambdaList::with_rest(STRING_PARAMETER_ONLY, ARGUMENTS_PARAMETER);
    let registrations: [(LambdaList, ncl_object::RustBuiltin); 18] = [
        (variadic, make_broadcast_adapter),
        (variadic, make_concatenated_adapter),
        (two, make_two_way_adapter),
        (two, make_echo_adapter),
        (one, make_synonym_adapter),
        (one, broadcast_streams_adapter),
        (one, concatenated_streams_adapter),
        (one, two_way_input_adapter),
        (one, two_way_output_adapter),
        (one, echo_input_adapter),
        (one, echo_output_adapter),
        (one, synonym_symbol_adapter),
        (sequence, read_sequence_adapter),
        (sequence_output, write_sequence_adapter),
        (optional, listen_adapter),
        (optional, clear_input_adapter),
        (optional, clear_output_adapter),
        (optional, force_output_adapter),
    ];
    for (name, (lambda_list, function)) in EXTENDED_BUILTINS.iter().zip(registrations) {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list,
                    convention: BuiltinConvention::Adapted,
                },
                function,
                pass_arguments,
            ),
        )?;
    }
    // The reader resolves this package before its first use loads the protocol into it.
    runtime.ensure_package(ctx, "NCL-GRAY").map(|_| ())
}
