use crate::form::LambdaSignature;
use crate::ids::NodeId;

use super::super::LowerError;

pub(in crate::lower) struct LambdaArity {
    pub(super) fixed_arguments: u8,
    pub(super) capture_count: u8,
    pub(super) required_indices: Vec<u8>,
    pub(super) optional_indices: Vec<u8>,
}

pub(in crate::lower) fn lambda_arity(
    node: NodeId,
    signature: &LambdaSignature,
    capture_count: usize,
) -> Result<LambdaArity, LowerError> {
    let parameter_count = signature
        .required
        .len()
        .saturating_add(signature.optional.len());
    let fixed_arguments =
        u8::try_from(parameter_count).map_err(|_| LowerError::TooManyParameters {
            node,
            count: parameter_count,
        })?;
    let capture_count = u8::try_from(capture_count).map_err(|_| LowerError::TooManyCaptures {
        node,
        count: capture_count,
    })?;
    let mut indices = 1..=fixed_arguments;
    let required_indices = indices.by_ref().take(signature.required.len()).collect();
    let optional_indices = indices.collect();
    Ok(LambdaArity {
        fixed_arguments,
        capture_count,
        required_indices,
        optional_indices,
    })
}
