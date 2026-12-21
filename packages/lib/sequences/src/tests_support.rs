use ncl_object::{LispError, ObjectError};
use std::fmt::Debug;

pub trait Must<T> {
    fn must(self, what: &str) -> T;
}

impl<T, E: Debug> Must<T> for Result<T, E> {
    #[track_caller]
    fn must(self, what: &str) -> T {
        self.unwrap_or_else(|error| panic!("{what}: {error:?}"))
    }
}

impl<T> Must<T> for Option<T> {
    #[track_caller]
    fn must(self, what: &str) -> T {
        self.unwrap_or_else(|| panic!("missing {what}"))
    }
}

pub trait StorageFailure {
    fn is_storage(&self) -> bool;
}

impl StorageFailure for ObjectError {
    fn is_storage(&self) -> bool {
        matches!(self, Self::Storage(_))
    }
}

impl StorageFailure for LispError {
    fn is_storage(&self) -> bool {
        matches!(self, Self::Object(error) if error.is_storage())
    }
}

pub fn is_storage_error<T, E: StorageFailure>(result: &Result<T, E>) -> bool {
    result.as_ref().is_err_and(StorageFailure::is_storage)
}

#[track_caller]
pub fn check(condition: bool) {
    assert!(condition);
}

#[track_caller]
pub fn check_eq<T: PartialEq + Debug>(left: T, right: T) {
    let pair = (left, right);
    assert_eq!(pair.0, pair.1);
}
