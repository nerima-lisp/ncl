use super::{FormatError, FormatErrorKind, PrintError};

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) struct ArgumentControlDepth;

impl ArgumentControlDepth {
    pub(super) fn enter() -> Result<Self, FormatError> {
        DEPTH.with(|depth| {
            let current = depth.get();
            if current >= 64 {
                return Err(FormatError::new(
                    0,
                    None,
                    FormatErrorKind::Print(PrintError::Object(ncl_object::ObjectError::Storage(
                        ncl_object::StorageCondition::CapacityExceeded,
                    ))),
                ));
            }
            depth.set(current + 1);
            Ok(Self)
        })
    }
}

impl Drop for ArgumentControlDepth {
    fn drop(&mut self) {
        DEPTH.with(|depth| depth.set(depth.get() - 1));
    }
}
