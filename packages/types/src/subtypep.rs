//! The `subtypep` relation.

use crate::typeset::bounds;
use crate::{TypeError, TypeSpecifier};

/// Decide whether every object of type `sub` is also of type `sup`.
///
/// The second element reports whether the answer is definite. Both types are
/// compared as sets of objects. A part whose members are not known here (a
/// class, a nested `satisfies`, and the like) yields `(false, false)` only when
/// the answer depends on it.
///
/// # Errors
///
/// Returns [`TypeError::UnexpandedDeftype`] when either operand names a
/// `deftype`, and [`TypeError::CannotInvoke`] for a `satisfies` operand.
pub fn subtypep(sub: &TypeSpecifier, sup: &TypeSpecifier) -> Result<(bool, bool), TypeError> {
    if sub == sup {
        return Ok((true, true));
    }
    if let TypeSpecifier::Deftype { name, .. } = sub {
        return Err(TypeError::UnexpandedDeftype(name.clone()));
    }
    if let TypeSpecifier::Deftype { name, .. } = sup {
        return Err(TypeError::UnexpandedDeftype(name.clone()));
    }
    if let TypeSpecifier::Satisfies(word) = sub {
        return Err(TypeError::CannotInvoke(word.clone()));
    }
    if let TypeSpecifier::Satisfies(word) = sup {
        return Err(TypeError::CannotInvoke(word.clone()));
    }
    let sub = bounds(sub);
    let sup = bounds(sup);
    if sub.upper.is_subset(&sup.lower) {
        Ok((true, true))
    } else if sub.lower.is_subset(&sup.upper) {
        Ok((false, false))
    } else {
        Ok((false, true))
    }
}
