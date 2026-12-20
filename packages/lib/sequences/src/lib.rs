//! Typed Common Lisp list and sequence builtins.

mod domain;
mod register;
#[cfg(test)]
mod test_support;

pub use register::register;
