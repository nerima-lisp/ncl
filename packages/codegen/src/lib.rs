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
    RegisterId, RuntimeAbi, RuntimeFunction, TYPE_ERROR_EXPECTED_LIST, X86_64Abi,
    common_lisp_builtin,
};
pub use frame::{FRAME_HEADER_WORDS, FrameLayout};
pub use lowering::compile_function;
pub use machine::{Block, CompiledFunction, DebugLocation, MachineFunction, MachineOp};
pub use machine_verify::MachineVerificationError;
pub use regalloc::{Allocation, AllocationTarget, LiveInterval, Location, allocate};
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
