//! Internal registry table access.
use super::{Mutex, ObjectError, RootedTable, Runtime, StorageCondition, Word};

impl Runtime {
    pub(crate) fn table(registry: &Mutex<Option<RootedTable>>) -> Result<Word, ObjectError> {
        registry
            .lock()
            .map_err(|_| ObjectError::Storage(StorageCondition::ThreadNotRegistered))?
            .as_ref()
            .map(|root| *root.slot)
            .ok_or(ObjectError::Layout)
    }
}
