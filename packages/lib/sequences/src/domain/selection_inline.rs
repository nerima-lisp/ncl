//! Element decisions that take neither a Lisp call nor an allocation, so that
//! nothing has to be rooted while they run.

use super::SelectionOptions;
use ncl_object::{BuiltinPackage, FunctionObject, Runtime, ThreadContext, Word};

/// A two-argument test decided without calling its function.
#[derive(Clone, Copy, Debug)]
pub(super) enum InlineTest {
    /// The default test.
    Eql,
    /// `#'=`, decided only between fixnums.
    NumberEqual,
}

impl InlineTest {
    /// The inline form of the test `options` name. A `:key` is not considered.
    pub(super) fn of(
        ctx: &ThreadContext,
        runtime: &Runtime,
        options: SelectionOptions,
    ) -> Option<Self> {
        match (options.test, options.test_not) {
            (None, None) => Some(Self::Eql),
            (Some(test), None) => {
                (standard_function(ctx, runtime, test)? == "=").then_some(Self::NumberEqual)
            }
            (None | Some(_), Some(_)) => None,
        }
    }

    /// Whether the test holds, or `None` when only the function can tell.
    pub(super) fn matches(self, ctx: &ThreadContext, left: Word, right: Word) -> Option<bool> {
        if left.is_fixnum() && right.is_fixnum() {
            return Some(left == right);
        }
        match self {
            Self::Eql => Some(ncl_lib_numbers::eql_words(ctx, left, right)),
            Self::NumberEqual => None,
        }
    }
}

type FixnumPredicate = fn(i64) -> bool;

/// The value a standard predicate has for every fixnum.
pub(super) fn fixnum_predicate(
    ctx: &ThreadContext,
    runtime: &Runtime,
    predicate: Word,
) -> Option<FixnumPredicate> {
    const PREDICATES: [(&str, FixnumPredicate); 5] = [
        ("ZEROP", |number| number == 0),
        ("PLUSP", |number| number > 0),
        ("MINUSP", |number| number < 0),
        ("EVENP", |number| number % 2 == 0),
        ("ODDP", |number| number % 2 != 0),
    ];
    let name = standard_function(ctx, runtime, predicate)?;
    PREDICATES
        .iter()
        .find_map(|(known, holds)| (*known == name).then_some(*holds))
}

/// The `COMMON-LISP` name `function` was registered under, when it is the
/// builtin function object itself and not a symbol or a replacement.
fn standard_function(
    ctx: &ThreadContext,
    runtime: &Runtime,
    function: Word,
) -> Option<&'static str> {
    let function = FunctionObject::try_from(function).ok()?;
    let identifier = runtime.builtin_identifier(ctx, function)?;
    (identifier.package == BuiltinPackage::CommonLisp).then(|| identifier.name.as_str())
}
