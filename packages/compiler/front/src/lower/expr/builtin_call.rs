//! Calls that compiled code makes straight to a native entry instead of
//! loading the symbol's function object.

use ncl_ir::{OpKind, Prim, Ty, ValueId};

use super::{Context, FunctionLowerer, LowerError, SymbolRef};

enum Direct {
    Prim(Prim),
    /// The name under which the native entry's address is registered.
    Builtin(&'static str),
}

/// `(COMMON-LISP function, argument count, lowering)`.
const DIRECT_CALLS: &[(&str, usize, Direct)] = &[
    ("+", 2, Direct::Builtin("+")),
    ("-", 2, Direct::Builtin("-")),
    ("*", 2, Direct::Builtin("*")),
    ("<", 2, Direct::Builtin("<")),
    ("1+", 1, Direct::Builtin("1+")),
    ("1-", 1, Direct::Builtin("1-")),
    ("CONS", 2, Direct::Builtin("CONS")),
    ("CAR", 1, Direct::Prim(Prim::Car)),
    ("CDR", 1, Direct::Prim(Prim::Cdr)),
    ("=", 2, Direct::Builtin("%=-2")),
    ("/=", 2, Direct::Builtin("%/=-2")),
    (">", 2, Direct::Builtin("%>-2")),
    (">=", 2, Direct::Builtin("%>=-2")),
    ("<=", 2, Direct::Builtin("%<=-2")),
    ("LOGAND", 2, Direct::Builtin("%LOGAND-2")),
    ("LOGIOR", 2, Direct::Builtin("%LOGIOR-2")),
    ("LOGXOR", 2, Direct::Builtin("%LOGXOR-2")),
    ("REM", 2, Direct::Builtin("%REM-2")),
    ("MOD", 2, Direct::Builtin("%MOD-2")),
    ("ZEROP", 1, Direct::Builtin("%ZEROP-1")),
    ("PLUSP", 1, Direct::Builtin("%PLUSP-1")),
    ("MINUSP", 1, Direct::Builtin("%MINUSP-1")),
    ("ODDP", 1, Direct::Builtin("%ODDP-1")),
    ("EVENP", 1, Direct::Builtin("%EVENP-1")),
    ("EQ", 2, Direct::Builtin("%EQ-2")),
    ("EQL", 2, Direct::Builtin("%EQL-2")),
    ("NULL", 1, Direct::Builtin("%NULL-1")),
    ("NOT", 1, Direct::Builtin("%NOT-1")),
    ("ATOM", 1, Direct::Builtin("%ATOM-1")),
    ("CONSP", 1, Direct::Builtin("%CONSP-1")),
    ("RPLACA", 2, Direct::Builtin("%RPLACA-2")),
    ("RPLACD", 2, Direct::Builtin("%RPLACD-2")),
];

impl Context<'_> {
    /// Returns `Ok(None)` when the call has no native entry, so the caller
    /// falls through to ordinary call lowering.
    pub(super) fn lower_direct_call(
        &self,
        f: &mut FunctionLowerer,
        name: &SymbolRef,
        values: &[ValueId],
    ) -> Result<Option<ValueId>, LowerError> {
        let Some((_, _, direct)) = DIRECT_CALLS
            .iter()
            .find(|(function, arity, _)| *arity == values.len() && name.is_common_lisp(function))
        else {
            return Ok(None);
        };
        if f.env().lookup_function(name).is_some() {
            return Ok(None);
        }
        f.safepoint()?;
        let args = values.to_vec();
        let kind = match direct {
            Direct::Prim(op) => OpKind::Prim {
                op: op.clone(),
                args,
                condition: None,
            },
            Direct::Builtin(entry) => OpKind::Builtin {
                name: (*entry).to_owned(),
                args,
                specialization: None,
                specialization_disabled: self.specialization_disabled(),
            },
        };
        let value = f.one(kind, Ty::Word)?;
        if self.preserve_multiple_values {
            f.none(OpKind::SetMultipleValues {
                values: vec![value],
            })?;
        }
        Ok(Some(value))
    }
}
