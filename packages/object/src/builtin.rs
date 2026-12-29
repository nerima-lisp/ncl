//! Calling convention metadata and the safe Rust builtin boundary.

use crate::{
    BuiltinPackage, LispError, ObjectError, Package, ProgramError, Runtime, ThreadContext,
    make_code_object, make_simple_fun, with_root,
};
use ncl_sys::{RootSlot, Word};

#[path = "builtin_registry.rs"]
mod registry;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum NclStatus {
    Ok = 0,
    Error = 1,
    NonLocalExit = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParameterType {
    Any,
    Fixnum,
    Integer,
    Number,
    List,
    Sequence,
    StringDesignator,
    FunctionDesignator,
    PackageDesignator,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Parameter {
    pub name: BuiltinName,
    pub ty: ParameterType,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LambdaList {
    pub required: &'static [Parameter],
    pub optional: &'static [Parameter],
    pub rest: Option<Parameter>,
    pub keys: &'static [Parameter],
    pub allow_other_keys: bool,
}

impl LambdaList {
    #[must_use]
    pub const fn new(
        required: &'static [Parameter],
        optional: &'static [Parameter],
        rest: Option<Parameter>,
        keys: &'static [Parameter],
        allow_other_keys: bool,
    ) -> Self {
        Self {
            required,
            optional,
            rest,
            keys,
            allow_other_keys,
        }
    }
    #[must_use]
    pub const fn min_arity(self) -> usize {
        self.required.len()
    }
    /// `None` for `&rest` and `&key` lists: CLHS 3.4.1.4 allows repeated keyword
    /// arguments, so neither has an upper bound.
    #[must_use]
    pub const fn max_arity(self) -> Option<usize> {
        if self.rest.is_some() || self.has_keys() {
            None
        } else {
            Some(self.required.len() + self.optional.len())
        }
    }
    /// Check that a call with `count` arguments matches the shape of this list.
    /// Keyword names are checked by the builtin that parses them.
    ///
    /// # Errors
    ///
    /// Returns the program error that `count` violates.
    pub const fn check_count(self, count: usize) -> Result<(), ProgramError> {
        let positional = self.required.len() + self.optional.len();
        let in_range = count >= self.min_arity()
            && (self.rest.is_some() || self.has_keys() || count <= positional);
        if !in_range {
            Err(ProgramError::WrongNumberOfArguments {
                minimum: self.min_arity(),
                maximum: self.max_arity(),
            })
        } else if self.rest.is_none()
            && count > positional
            && !(count - positional).is_multiple_of(2)
        {
            Err(ProgramError::OddKeywordArguments)
        } else {
            Ok(())
        }
    }
    const fn has_keys(self) -> bool {
        !self.keys.is_empty() || self.allow_other_keys
    }
    #[must_use]
    pub const fn is_direct(self) -> bool {
        self.optional.is_empty() && self.rest.is_none() && self.keys.is_empty()
    }
    #[must_use]
    pub const fn fixed(required: &'static [Parameter]) -> Self {
        Self::new(required, &[], None, &[], false)
    }
    #[must_use]
    pub const fn with_optional(
        required: &'static [Parameter],
        optional: &'static [Parameter],
    ) -> Self {
        Self::new(required, optional, None, &[], false)
    }
    #[must_use]
    pub const fn with_rest(required: &'static [Parameter], rest: Parameter) -> Self {
        Self::new(required, &[], Some(rest), &[], false)
    }
    #[must_use]
    pub const fn with_keys(
        required: &'static [Parameter],
        keys: &'static [Parameter],
        allow_other_keys: bool,
    ) -> Self {
        Self::new(required, &[], None, keys, allow_other_keys)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Arity(u8);

impl Arity {
    #[must_use]
    pub const fn exact(value: u8) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinConvention {
    Direct(Arity),
    Adapted,
}

impl BuiltinConvention {
    #[must_use]
    pub const fn direct(self) -> bool {
        matches!(self, Self::Direct(_))
    }

    #[must_use]
    pub const fn arity(self) -> Option<Arity> {
        match self {
            Self::Direct(arity) => Some(arity),
            Self::Adapted => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Builtin {
    pub lambda_list: LambdaList,
    pub convention: BuiltinConvention,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BuiltinName(&'static str);

impl BuiltinName {
    #[must_use]
    ///
    /// # Panics
    ///
    /// Panics during const evaluation when the name is empty or non-ASCII.
    pub const fn new(value: &'static str) -> Self {
        assert!(value.is_ascii() && !value.is_empty());
        Self(value)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BuiltinIdentifier {
    pub package: BuiltinPackage,
    pub name: BuiltinName,
}

impl BuiltinIdentifier {
    #[must_use]
    pub const fn new(package: BuiltinPackage, name: BuiltinName) -> Self {
        Self { package, name }
    }
}

#[repr(C)]
#[derive(Debug, Default)]
pub struct MultipleValues {
    values: Vec<Word>,
    explicit: bool,
}
impl MultipleValues {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            values: Vec::new(),
            explicit: false,
        }
    }
    pub fn clear(&mut self) {
        self.values.clear();
        self.explicit = false;
    }
    pub fn set(&mut self, values: &[Word]) {
        self.values = values.to_vec();
        self.explicit = true;
    }
    pub fn push(&mut self, value: Word) {
        self.values.push(value);
        self.explicit = true;
    }
    /// Whether the callback explicitly set its returned value list.
    #[must_use]
    pub const fn is_explicit(&self) -> bool {
        self.explicit
    }
    #[must_use]
    pub fn as_slice(&self) -> &[Word] {
        &self.values
    }
    #[must_use]
    pub const fn len(&self) -> usize {
        self.values.len()
    }
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FunctionObject(Word);
impl TryFrom<Word> for FunctionObject {
    type Error = ObjectError;
    fn try_from(value: Word) -> Result<Self, Self::Error> {
        if value == Word::UNBOUND || value.lowtag() != ncl_sys::LowTag::OtherPointer as u8 {
            return Err(ObjectError::TypeError);
        }
        Ok(Self(value))
    }
}
impl From<FunctionObject> for Word {
    fn from(value: FunctionObject) -> Self {
        value.0
    }
}
impl FunctionObject {
    #[must_use]
    pub const fn as_word(self) -> Word {
        self.0
    }
    #[must_use]
    pub fn is_unbound(self) -> bool {
        self.0 == Word::UNBOUND
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BuiltinArgs<'a> {
    words: &'a [Word],
    rooted: Option<&'a [RootSlot<'a>]>,
}

impl<'a> BuiltinArgs<'a> {
    #[must_use]
    pub const fn new(words: &'a [Word]) -> Self {
        Self {
            words,
            rooted: None,
        }
    }

    pub(crate) const fn from_rooted(words: &'a [Word], rooted: &'a [RootSlot<'a>]) -> Self {
        Self {
            words,
            rooted: Some(rooted),
        }
    }

    #[must_use]
    pub const fn len(self) -> usize {
        self.words.len()
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.words.is_empty()
    }

    /// Expose the validated argument slice to an adapter implementation.
    #[must_use]
    pub const fn as_slice(self) -> &'a [Word] {
        self.words
    }

    #[must_use]
    pub fn get(self, index: usize) -> Option<Word> {
        self.rooted
            .and_then(|rooted| rooted.get(index).map(|value| value.get()))
            .or_else(|| self.words.get(index).copied())
    }

    /// Return a required argument.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectError::TypeError`] when the argument is absent.
    pub fn required(self, index: usize) -> Result<Word, ObjectError> {
        self.get(index).ok_or(ObjectError::TypeError)
    }
}

pub type RustBuiltin = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;
pub type LispErrorConverter =
    fn(&mut ThreadContext, &Runtime, LispError) -> Result<Word, ObjectError>;
pub type KeywordAdapter = fn(&BuiltinArgs<'_>) -> Result<Vec<Word>, super::ObjectError>;
pub type RegisterFn = fn(&super::Runtime);

#[derive(Clone, Copy, Debug)]
pub struct BuiltinImplementation {
    pub descriptor: Builtin,
    /// Native entry address stored in the function object's ENTRY slot.
    pub entry: usize,
    pub function: RustBuiltin,
    pub keyword_adapter: Option<KeywordAdapter>,
    /// This builtin may invoke the evaluator recursively.
    pub nested_evaluation: bool,
}

#[derive(Debug)]
pub struct BuiltinEntry {
    pub(crate) function: Box<Word>,
    pub(crate) identifier: BuiltinIdentifier,
    pub(crate) implementation: BuiltinImplementation,
    pub(crate) _token: ncl_sys::RootToken,
}

impl Runtime {
    /// Record the native entry used by generated code for an existing builtin.
    pub fn register_builtin_address(&self, identifier: BuiltinIdentifier, address: usize) {
        self.builtin_addresses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(identifier, address);
    }

    /// Return the native entry registered for a typed builtin identifier.
    #[must_use]
    pub fn builtin_address(&self, identifier: BuiltinIdentifier) -> Option<u64> {
        self.builtin_addresses
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&identifier)
            .copied()
            .and_then(|entry| u64::try_from(entry).ok())
    }

    /// Register a safe Rust builtin and install its function object in a symbol cell.
    ///
    /// # Errors
    ///
    /// Returns an allocation, layout, or storage error.
    pub fn register_builtin(
        &self,
        ctx: &mut ThreadContext,
        identifier: BuiltinIdentifier,
        implementation: BuiltinImplementation,
    ) -> Result<FunctionObject, ObjectError> {
        let package = identifier.package.as_str();
        let name = identifier.name.as_str();
        let package_word = self.ensure_package(ctx, package)?;
        let (mut symbol, _) = Package::from_word(package_word).intern(ctx, self, name)?;
        with_root(ctx, &mut symbol, |ctx, symbol| {
            // Never replaced: dropping a `RootedWord` leaves its root registered.
            self.builtin_symbols
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .entry(identifier)
                .or_insert_with(|| crate::runtime::RootedWord::new(&self.heap, *symbol));
            let mut lambda_list = crate::make_string(
                ctx,
                self,
                &implementation
                    .descriptor
                    .lambda_list
                    .required
                    .iter()
                    .map(|parameter| parameter.name.as_str())
                    .collect::<String>()
                    .chars()
                    .collect::<Vec<_>>(),
            )?;
            with_root(ctx, &mut lambda_list, |ctx, lambda_list| {
                let code = make_code_object(ctx, self, 0, 0, Word::NIL, Word::NIL, Word::NIL)?;
                let entry = if implementation.entry == 0 {
                    self.generic_builtin_entry()
                } else {
                    implementation.entry
                };
                let function = make_simple_fun(ctx, self, entry, *symbol, *lambda_list, code)?;
                let mut function_word = function.as_word();
                with_root(ctx, &mut function_word, |ctx, function_word| {
                    ctx.write_object_slot(
                        *symbol,
                        crate::layout::symbol_offset::FUNCTION,
                        *function_word,
                    )?;
                    self.define_function(ctx, package, name, *function_word)?;
                    let mut builtins = self
                        .builtins
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let index = crate::object_access::fix(builtins.len())?;
                    ctx.write_object_slot(
                        *function_word,
                        crate::function_offset::BUILTIN_INDEX,
                        index,
                    )?;
                    let mut rooted_function = Box::new(*function_word);
                    let token = ncl_sys::push_heap_root(&self.heap, &mut rooted_function);
                    builtins.push(BuiltinEntry {
                        function: rooted_function,
                        identifier,
                        implementation,
                        _token: token,
                    });
                    drop(builtins);
                    self.builtin_addresses
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .insert(identifier, entry);
                    FunctionObject::try_from(*function_word)
                })
            })
        })
    }

    /// Call a registered builtin through the safe Rust boundary.
    ///
    /// # Errors
    ///
    /// Returns an arity, pending-condition, or builtin callback error.
    pub fn call_builtin(
        &self,
        ctx: &mut ThreadContext,
        function: FunctionObject,
        args: &[Word],
    ) -> Result<Word, ObjectError> {
        let result = self.call_registered_builtin(ctx, function, args, &mut MultipleValues::new());
        let pending_errors = ctx.take_pending_runtime_errors();
        match result {
            Err(error) => Err(error),
            Ok(value) => {
                if pending_errors.native.is_some() {
                    Err(ObjectError::Layout)
                } else if let Some(error) = pending_errors.object {
                    Err(error)
                } else if pending_errors.lisp.is_some() {
                    Err(ObjectError::ControlError)
                } else {
                    Ok(value)
                }
            }
        }
    }
}
