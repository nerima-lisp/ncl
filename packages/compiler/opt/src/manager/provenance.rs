use ncl_ir::{Function, VerifyError};

use crate::Module;

pub(super) fn verify_errors(function: &Function) -> Vec<VerifyError> {
    ncl_ir::verify(function).err().unwrap_or_default()
}

fn address_liveness_errors(errors: &[VerifyError]) -> impl Iterator<Item = &VerifyError> {
    errors.iter().filter(|error| {
        matches!(
            error,
            VerifyError::AddressLiveAcross { .. } | VerifyError::UnprovenAddressProvenance { .. }
        )
    })
}

pub(super) fn added_provenance_errors(
    previous: &[VerifyError],
    current: &[VerifyError],
) -> Vec<VerifyError> {
    let mut unmatched = address_liveness_errors(previous).collect::<Vec<_>>();
    let mut added = Vec::new();
    for error in address_liveness_errors(current) {
        if let Some(index) = unmatched.iter().position(|existing| *existing == error) {
            unmatched.remove(index);
        } else {
            added.push(error.clone());
        }
    }
    added
}

pub(super) fn new_module_provenance_errors(
    before: &Module,
    after: &Module,
) -> Vec<(String, VerifyError)> {
    let mut added = Vec::new();
    for function in &after.functions {
        let previous = before
            .functions
            .iter()
            .find(|candidate| candidate.id == function.id)
            .map_or_else(Vec::new, verify_errors);
        added.extend(
            added_provenance_errors(&previous, &verify_errors(function))
                .into_iter()
                .map(|error| (function.name.clone(), error)),
        );
    }
    added
}
