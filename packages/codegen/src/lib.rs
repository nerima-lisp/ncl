//! Machine-level contracts shared by the native code-generation lanes.

mod abi;
mod frame;
mod isa_x86_64;
mod lowering;
mod machine;
mod machine_verify;
mod regalloc;
mod relocation;
mod safepoint;
mod target;
mod target_x86_64;
mod templates;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_aarch64;
#[cfg(test)]
mod tests_lambda_prologue;
#[cfg(test)]
mod tests_machine_safepoint_pc;
#[cfg(test)]
mod tests_machine_verify;
#[cfg(test)]
mod tests_x86_64;
#[cfg(test)]
#[cfg(target_arch = "x86_64")]
mod tests_x86_64_abi;
#[cfg(test)]
mod tests_x86_64_fixture;
#[cfg(test)]
mod tests_x86_64_golden;

pub use abi::{
    Aarch64Abi, AbiError, BuiltinAddressProvider, BuiltinAddressTable, ConstantName, ContextField,
    RegisterId, RuntimeAbi, RuntimeFunction, StackCheck, TYPE_ERROR_EXPECTED_LIST, X86_64Abi,
    common_lisp_builtin,
};
pub use frame::{FRAME_HEADER_WORDS, FrameLayout};
pub use lowering::compile_function;
pub use machine::{Block, CompiledFunction, DebugLocation, MachineFunction, MachineOp};
pub use machine_verify::MachineVerificationError;
pub use regalloc::{Allocation, AllocationTarget, LiveInterval, Location, LocationIndex, allocate};
pub use relocation::{Relocation, RelocationError, RelocationKind, relocations_from_fixups};
pub use safepoint::{
    FLAG_ALLOCATION_SLOW, FLAG_CALL, FLAG_HAS_DERIVED_ADDRESS, FLAG_LOOP_BACKEDGE, MapError,
    SafepointMap,
};
pub use target::{
    AArch64TargetIsa, TargetIsa, compile_function_aarch64,
    compile_function_aarch64_preserving_multiple_values,
};
pub use target_x86_64::{
    compile_function_x86_64, compile_function_x86_64_preserving_multiple_values,
};
pub use templates::TemplateKind;

pub(crate) const fn immediate_constant_word(constant: &ncl_ir::Constant) -> Option<u64> {
    match constant {
        ncl_ir::Constant::Fixnum(value) => Some(ncl_sys::Word::fixnum(*value).bits()),
        ncl_ir::Constant::Character(value) => Some(ncl_sys::Word::character(*value).bits()),
        ncl_ir::Constant::Nil => Some(ncl_sys::Word::NIL.bits()),
        // check-added-lines: allow(unbound) IR explicitly represents this immediate sentinel.
        ncl_ir::Constant::Unbound => Some(ncl_sys::Word::UNBOUND.bits()),
        ncl_ir::Constant::T => Some(ncl_sys::Word::TRUE.bits()),
        ncl_ir::Constant::SingleFloat(_)
        | ncl_ir::Constant::DoubleFloat(_)
        | ncl_ir::Constant::Symbol { .. }
        | ncl_ir::Constant::Package(_)
        | ncl_ir::Constant::UninternedSymbol { .. }
        | ncl_ir::Constant::Object(_)
        | ncl_ir::Constant::LiteralObject { .. }
        | ncl_ir::Constant::HeldObject { .. }
        | ncl_ir::Constant::StringBytes(_)
        | ncl_ir::Constant::Structure { .. }
        | ncl_ir::Constant::FunctionEntry(_)
        | ncl_ir::Constant::Bignum { .. }
        | ncl_ir::Constant::Ratio { .. }
        | ncl_ir::Constant::Complex { .. } => None,
    }
}

pub(crate) fn checked_u32(value: usize) -> Result<u32, CodegenError> {
    u32::try_from(value).map_err(|_| CodegenError::FrameOverflow)
}

pub(crate) fn checked_i64(value: usize) -> Result<i64, CodegenError> {
    i64::try_from(value).map_err(|_| CodegenError::FrameOverflow)
}

pub(crate) fn checked_u16(value: u32) -> Result<u16, CodegenError> {
    u16::try_from(value).map_err(|_| CodegenError::FrameOverflow)
}
/// Errors produced while constructing machine-level code-generation data.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodegenError {
    /// The input IR function has no basic blocks.
    EmptyFunction,
    /// An IR block refers to an unknown block.
    UnknownBlock(ncl_ir::BlockId),
    /// An IR value has no assigned frame slot.
    UnknownValue(ncl_ir::ValueId),
    /// The target encoder rejected an instruction.
    Encode(String),
    /// The runtime ABI could not provide a requested layout or address.
    Abi(String),
    /// Frame layout arithmetic overflowed.
    FrameOverflow,
    /// The IR allocation or final machine frame failed verification.
    MachineVerification(MachineVerificationError),
    /// An IR operation refers to a constant-table entry that cannot be indexed.
    InvalidConstantIndex {
        /// The requested constant-table index.
        index: u32,
        /// The number of entries in the constant table.
        length: usize,
    },
    /// The function returns more values than the fixed runtime area can hold.
    MultipleValueAreaOverflow {
        /// Number of values requested by the function.
        count: usize,
        /// Number of words available in the runtime area.
        capacity: usize,
    },
    /// The x86-64 backend does not execute non-local exits.
    NonLocalExitUnsupported,
    /// The fixed-template backend does not have the runtime contract needed for an operation.
    Unsupported(String),
}

impl core::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EmptyFunction => f.write_str("function has no blocks"),
            Self::UnknownBlock(id) => write!(f, "unknown block {id}"),
            Self::UnknownValue(id) => write!(f, "unknown value {id}"),
            Self::Encode(message) => write!(f, "encoding failed: {message}"),
            Self::Abi(message) => write!(f, "runtime ABI error: {message}"),
            Self::FrameOverflow => f.write_str("frame layout overflowed"),
            Self::MachineVerification(error) => write!(f, "{error}"),
            Self::InvalidConstantIndex { index, length } => {
                write!(
                    f,
                    "constant index {index} is out of range for table of length {length}"
                )
            }
            Self::MultipleValueAreaOverflow { count, capacity } => {
                write!(
                    f,
                    "multiple-value area holds {capacity} words, function returns {count}"
                )
            }
            Self::NonLocalExitUnsupported => {
                f.write_str("non-local exits are unsupported on x86-64")
            }
            Self::Unsupported(message) => write!(f, "unsupported operation: {message}"),
        }
    }
}

impl std::error::Error for CodegenError {}

impl From<MachineVerificationError> for CodegenError {
    fn from(error: MachineVerificationError) -> Self {
        Self::MachineVerification(error)
    }
}

#[cfg(test)]
mod codegen_contract_tests {
    use super::{CodegenError, MachineVerificationError};

    #[test]
    fn immediate_constants_are_distinguished_from_code_object_constants() {
        use ncl_ir::{Constant, FunctionId};
        use ncl_sys::Word;
        for (constant, expected) in [
            (Constant::Fixnum(-7), Word::fixnum(-7).bits()),
            (Constant::Character(65), Word::character(65).bits()),
            (Constant::Nil, Word::NIL.bits()),
            (Constant::Unbound, Word::UNBOUND.bits()),
            (Constant::T, Word::TRUE.bits()),
        ] {
            assert_eq!(super::immediate_constant_word(&constant), Some(expected));
        }
        assert_eq!(
            super::immediate_constant_word(&Constant::FunctionEntry(FunctionId(7))),
            None
        );
        assert_eq!(
            super::immediate_constant_word(&Constant::StringBytes(vec![65])),
            None
        );
    }

    #[test]
    fn abi_errors_and_context_field_names_are_stable() {
        use super::{AbiError, ContextField, RuntimeFunction};
        let fields = [
            (ContextField::TlabBump, "tlab_bump"),
            (ContextField::TlabLimit, "tlab_limit"),
            (ContextField::SafepointRequest, "safepoint_request"),
            (ContextField::Pending, "pending"),
            (ContextField::MultipleValueCount, "mv_count"),
            (ContextField::MultipleValueArea, "mv_area"),
            (ContextField::Handler, "handler"),
            (ContextField::Cleanup, "cleanup"),
            (ContextField::Catch, "catch"),
            (ContextField::RuntimeErrorFlags, "runtime_error_flags"),
        ];
        for (field, expected) in fields {
            assert_eq!(field.identifier(), expected);
        }
        assert_eq!(
            AbiError::UnsupportedContextField(ContextField::Handler).to_string(),
            "context offset is unavailable: Handler",
        );
        assert_eq!(
            AbiError::UnsupportedRuntimeFunction(RuntimeFunction::SignalTypeError).to_string(),
            "runtime address is unavailable: SignalTypeError",
        );
        let id = ncl_object::BuiltinIdentifier::new(
            ncl_object::BuiltinPackage::CommonLisp,
            ncl_object::BuiltinName::new("CAR"),
        );
        assert_eq!(
            AbiError::MissingBuiltin(id).to_string(),
            "builtin address is unavailable: COMMON-LISP::CAR"
        );
    }

    #[test]
    fn codegen_errors_describe_their_cause() {
        let cases = [
            (
                CodegenError::EmptyFunction,
                "function has no blocks".to_owned(),
            ),
            (
                CodegenError::UnknownBlock(ncl_ir::BlockId(3)),
                format!("unknown block {}", ncl_ir::BlockId(3)),
            ),
            (
                CodegenError::UnknownValue(ncl_ir::ValueId(4)),
                format!("unknown value {}", ncl_ir::ValueId(4)),
            ),
            (
                CodegenError::Encode("bad instruction".into()),
                "encoding failed: bad instruction".to_owned(),
            ),
            (
                CodegenError::Abi("missing entry".into()),
                "runtime ABI error: missing entry".to_owned(),
            ),
            (
                CodegenError::FrameOverflow,
                "frame layout overflowed".to_owned(),
            ),
            (
                CodegenError::MachineVerification(MachineVerificationError::IntervalMismatch),
                "machine verification failed: IntervalMismatch".to_owned(),
            ),
            (
                CodegenError::InvalidConstantIndex {
                    index: 7,
                    length: 2,
                },
                "constant index 7 is out of range for table of length 2".to_owned(),
            ),
            (
                CodegenError::MultipleValueAreaOverflow {
                    count: 5,
                    capacity: 4,
                },
                "multiple-value area holds 4 words, function returns 5".to_owned(),
            ),
            (
                CodegenError::NonLocalExitUnsupported,
                "non-local exits are unsupported on x86-64".to_owned(),
            ),
            (
                CodegenError::Unsupported("bad primitive".into()),
                "unsupported operation: bad primitive".to_owned(),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
        }
    }
}
