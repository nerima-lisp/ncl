//! Settings of a single read.

use std::cell::Cell;

use ncl_object::{Runtime, ThreadContext};

use crate::error::ReadError;
use crate::readtable::Readtable;

/// The float format used when a token has no explicit float marker.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FloatFormat {
    /// Single-float (the default).
    SingleFloat,
    /// Double-float.
    DoubleFloat,
}

/// The radix used to interpret integer tokens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadBase {
    value: u32,
    dynamic: bool,
}

impl ReadBase {
    /// Construct a radix in the Common Lisp range `2..=36`.
    ///
    /// # Errors
    /// Returns [`ReadError::InvalidBase`] when `base` is outside the range.
    pub const fn new(base: u32) -> Result<Self, ReadError> {
        if base < 2 || base > 36 {
            Err(ReadError::InvalidBase(base))
        } else {
            Ok(Self {
                value: base,
                dynamic: false,
            })
        }
    }

    /// Read the runtime's live `*READ-BASE*` value for each token.
    #[must_use]
    pub const fn dynamic(self) -> Self {
        Self {
            dynamic: true,
            ..self
        }
    }

    /// Return the numeric radix for the object-layer parser boundary.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.value
    }

    /// Whether the radix comes from the runtime's live `*READ-BASE*` value.
    #[must_use]
    pub const fn is_dynamic(self) -> bool {
        self.dynamic
    }
}

/// Whether `#.` reader evaluation is permitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadEvaluation {
    /// Permit the `#.` syntax, subject to evaluator availability.
    Enabled,
    /// Reject the `#.` syntax.
    Disabled,
    /// Read the live `*READ-EVAL*` value at each runtime `#.` dispatch.
    Dynamic,
}

/// Whether forms are constructed or discarded while reading.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadSuppression {
    /// Construct and return the form.
    Keep,
    /// Read the form for syntax only and return `NIL`.
    Discard,
    /// Read the live `*READ-SUPPRESS*` value at each form boundary.
    Dynamic,
}

/// A package name selected as the current reader package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageName(String);

impl PackageName {
    /// Construct a non-empty package name.
    ///
    /// # Errors
    /// Returns [`ReadError::InvalidSymbolToken`] when `name` is empty.
    pub fn new(name: impl Into<String>) -> Result<Self, ReadError> {
        let name = name.into();
        if name.is_empty() {
            Err(ReadError::InvalidSymbolToken(name))
        } else {
            Ok(Self(name))
        }
    }

    /// Borrow the package name at the runtime lookup boundary.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Options controlling a single [`read`](crate::read) call.
///
/// Runtime reads the live `*read-eval*`, `*read-base*`, and `*read-suppress*`
/// values at their use sites. `*readtable*` dynamic rebinding is not wired yet,
/// so the readtable is passed explicitly.
#[derive(Clone, Debug)]
pub struct ReadOptions {
    readtable: Readtable,
    read_base: ReadBase,
    dynamic_read_base: Cell<Option<u32>>,
    read_eval: ReadEvaluation,
    read_suppress: ReadSuppression,
    dynamic_read_suppression: Cell<Option<bool>>,
    read_default_float_format: FloatFormat,
    current_package: Option<PackageName>,
    open_backquotes: Cell<Option<u32>>,
}

impl ReadOptions {
    /// Options with the standard readtable and default dynamic-variable values.
    ///
    /// # Errors
    /// Returns an object-layer failure when the readtable cannot be built.
    pub fn standard(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Self, ReadError> {
        Ok(Self {
            readtable: crate::readtable::standard_readtable(ctx, runtime)?,
            read_base: ReadBase {
                value: 10,
                dynamic: false,
            },
            dynamic_read_base: Cell::new(None),
            read_eval: ReadEvaluation::Enabled,
            read_suppress: ReadSuppression::Keep,
            dynamic_read_suppression: Cell::new(None),
            read_default_float_format: FloatFormat::SingleFloat,
            current_package: None,
            open_backquotes: Cell::new(Some(0)),
        })
    }

    /// Set the active readtable.
    pub const fn set_readtable(&mut self, readtable: Readtable) {
        self.readtable = readtable;
    }

    /// Set the integer radix.
    pub const fn set_read_base(&mut self, base: ReadBase) {
        self.read_base = base;
    }

    /// Set whether reader evaluation is enabled.
    pub const fn set_read_evaluation(&mut self, evaluation: ReadEvaluation) {
        self.read_eval = evaluation;
    }

    /// Set whether forms are suppressed.
    pub const fn set_read_suppression(&mut self, suppression: ReadSuppression) {
        self.read_suppress = suppression;
    }

    /// Set the current value used when suppression is dynamic.
    pub fn set_dynamic_read_suppression(&mut self, suppressed: bool) {
        self.dynamic_read_suppression.set(Some(suppressed));
    }

    /// Set the default float format.
    pub const fn set_default_float_format(&mut self, format: FloatFormat) {
        self.read_default_float_format = format;
    }

    /// Set the current package used for unqualified symbols.
    ///
    /// # Errors
    /// Returns [`ReadError::InvalidSymbolToken`] for an empty package name.
    pub fn set_current_package(&mut self, package: impl Into<String>) -> Result<(), ReadError> {
        self.current_package = Some(PackageName::new(package)?);
        Ok(())
    }

    /// Return the active readtable.
    #[must_use]
    pub const fn readtable(&self) -> Readtable {
        self.readtable
    }

    /// Return the configured radix.
    #[must_use]
    pub const fn read_base(&self) -> ReadBase {
        self.read_base
    }

    /// Return the reader evaluation mode.
    #[must_use]
    pub const fn read_evaluation(&self) -> ReadEvaluation {
        self.read_eval
    }

    /// Return the suppression mode.
    #[must_use]
    pub const fn read_suppression(&self) -> ReadSuppression {
        self.read_suppress
    }

    pub(crate) const fn cached_read_base(&self) -> Option<u32> {
        self.dynamic_read_base.get()
    }

    pub(crate) fn cache_read_base(&self, base: u32) {
        self.dynamic_read_base.set(Some(base));
    }

    pub(crate) const fn cached_read_suppression(&self) -> Option<bool> {
        self.dynamic_read_suppression.get()
    }

    pub(crate) fn cache_read_suppression(&self, suppressed: bool) {
        self.dynamic_read_suppression.set(Some(suppressed));
    }

    /// How many backquotes enclose the form being read, or `None` when a macro
    /// function reads it, which cannot tell.
    pub(crate) const fn open_backquotes(&self) -> Option<u32> {
        self.open_backquotes.get()
    }

    pub(crate) fn set_open_backquotes(&self, count: Option<u32>) {
        self.open_backquotes.set(count);
    }

    /// Return the default float format.
    #[must_use]
    pub const fn default_float_format(&self) -> FloatFormat {
        self.read_default_float_format
    }

    /// Return the current package, if one was configured.
    #[must_use]
    pub const fn current_package(&self) -> Option<&PackageName> {
        self.current_package.as_ref()
    }
}
