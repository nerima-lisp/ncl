use super::Module;
use super::provenance::{added_provenance_errors, verify_errors};
use crate::verification_failure;
use ncl_ir::{Function, VerifyError};

/// The module as of the last accepted pass, with each function's verifier result.
///
/// Verification looks at one function at a time, so a result stays valid until that function
/// changes.
#[derive(Debug)]
pub(super) struct Baseline {
    module: Module,
    errors: Vec<Option<Vec<VerifyError>>>,
}

/// Verifier results for a function that a pass may have changed.
#[derive(Debug)]
pub(super) struct Candidate {
    errors: Option<Vec<VerifyError>>,
    /// Address provenance errors that the accepted function does not have.
    pub(super) added_errors: Vec<VerifyError>,
}

impl Baseline {
    pub(super) fn new(module: &Module) -> Self {
        Self {
            module: module.clone(),
            errors: vec![None; module.functions.len()],
        }
    }

    pub(super) const fn module(&self) -> &Module {
        &self.module
    }

    /// Verifies `function` against the accepted function at `index`.
    ///
    /// The comparison covers the function itself because a pass can change it and report `false`.
    pub(super) fn check(&mut self, index: usize, function: &Function) -> Candidate {
        let accepted = self.module.functions.get(index);
        if accepted == Some(function) {
            return Candidate {
                errors: None,
                added_errors: Vec::new(),
            };
        }
        let errors = verify_errors(function);
        let previous = accepted
            .zip(self.errors.get_mut(index))
            .map(|(accepted, known)| {
                known
                    .get_or_insert_with(|| verify_errors(accepted))
                    .as_slice()
            })
            .unwrap_or_default();
        let added_errors = added_provenance_errors(previous, &errors);
        Candidate {
            errors: Some(errors),
            added_errors,
        }
    }

    /// Makes `function` the accepted function at `index`.
    pub(super) fn accept(&mut self, index: usize, function: &Function, candidate: Candidate) {
        if let Some(accepted) = self.module.functions.get_mut(index) {
            accepted.clone_from(function);
        }
        if let Some(known) = self.errors.get_mut(index)
            && candidate.errors.is_some()
        {
            *known = candidate.errors;
        }
    }

    /// Puts the accepted function at `index` back into `function`.
    pub(super) fn restore(&self, index: usize, function: &mut Function) {
        if let Some(accepted) = self.module.functions.get(index) {
            function.clone_from(accepted);
        }
    }

    /// Returns the first failure in module order, as [`Module::verify`] does.
    pub(super) fn verify(&mut self) -> Result<(), String> {
        for (function, known) in self.module.functions.iter().zip(&mut self.errors) {
            let errors = known.get_or_insert_with(|| verify_errors(function));
            if !errors.is_empty() {
                return Err(verification_failure(function, errors));
            }
        }
        Ok(())
    }
}
