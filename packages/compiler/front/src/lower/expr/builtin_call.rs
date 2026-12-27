//! Calls that compiled code makes straight to a native entry instead of
//! loading the symbol's function object.

use ncl_ir::{OpKind, Prim, Ty, ValueId};

use super::{Context, FunctionLowerer, LowerError, SymbolRef};

enum Direct {
    Prim(Prim),
    /// The name under which the native entry's address is registered.
    Builtin(&'static str),
    StoreThroughThreeSubscripts,
}

enum Step {
    Prim(Prim),
    Builtin(&'static str),
    PackSubscripts,
    StorePacked,
}

const CL: &str = "COMMON-LISP";
const EXT: &str = "NCL-EXT";

/// `(package, function, argument count, lowering)`.
const DIRECT_CALLS: &[(&str, &str, usize, Direct)] = &[
    (CL, "+", 2, Direct::Builtin("+")),
    (CL, "-", 2, Direct::Builtin("-")),
    (CL, "*", 2, Direct::Builtin("*")),
    (CL, "<", 2, Direct::Builtin("<")),
    (CL, "1+", 1, Direct::Builtin("1+")),
    (CL, "1-", 1, Direct::Builtin("1-")),
    (CL, "CONS", 2, Direct::Builtin("CONS")),
    (CL, "CODE-CHAR", 1, Direct::Builtin("%CODE-CHAR-1")),
    (
        CL,
        "VECTOR-PUSH-EXTEND",
        2,
        Direct::Builtin("%VECTOR-PUSH-EXTEND-2"),
    ),
    (CL, "CAR", 1, Direct::Prim(Prim::Car)),
    (CL, "CDR", 1, Direct::Prim(Prim::Cdr)),
    (CL, "=", 2, Direct::Builtin("%=-2")),
    (CL, "/=", 2, Direct::Builtin("%/=-2")),
    (CL, ">", 2, Direct::Builtin("%>-2")),
    (CL, ">=", 2, Direct::Builtin("%>=-2")),
    (CL, "<=", 2, Direct::Builtin("%<=-2")),
    (CL, "LOGAND", 2, Direct::Builtin("%LOGAND-2")),
    (CL, "LOGIOR", 2, Direct::Builtin("%LOGIOR-2")),
    (CL, "LOGXOR", 2, Direct::Builtin("%LOGXOR-2")),
    (CL, "REM", 2, Direct::Builtin("%REM-2")),
    (CL, "MOD", 2, Direct::Builtin("%MOD-2")),
    (CL, "ZEROP", 1, Direct::Builtin("%ZEROP-1")),
    (CL, "PLUSP", 1, Direct::Builtin("%PLUSP-1")),
    (CL, "MINUSP", 1, Direct::Builtin("%MINUSP-1")),
    (CL, "ODDP", 1, Direct::Builtin("%ODDP-1")),
    (CL, "EVENP", 1, Direct::Builtin("%EVENP-1")),
    (CL, "EQ", 2, Direct::Builtin("%EQ-2")),
    (CL, "EQL", 2, Direct::Builtin("%EQL-2")),
    (CL, "NULL", 1, Direct::Builtin("%NULL-1")),
    (CL, "NOT", 1, Direct::Builtin("%NOT-1")),
    (CL, "ATOM", 1, Direct::Builtin("%ATOM-1")),
    (CL, "CONSP", 1, Direct::Builtin("%CONSP-1")),
    (CL, "RPLACA", 2, Direct::Builtin("%RPLACA-2")),
    (CL, "RPLACD", 2, Direct::Builtin("%RPLACD-2")),
    (CL, "AREF", 2, Direct::Builtin("%AREF-2")),
    (CL, "AREF", 3, Direct::Builtin("%AREF-3")),
    (CL, "AREF", 4, Direct::Builtin("%AREF-4")),
    (EXT, "AREF-SET", 3, Direct::Builtin("%AREF-SET-3")),
    (EXT, "AREF-SET", 4, Direct::Builtin("%AREF-SET-4")),
    (EXT, "AREF-SET", 5, Direct::StoreThroughThreeSubscripts),
    (CL, "SVREF", 2, Direct::Builtin("%SVREF-2")),
    (EXT, "SVREF-SET", 3, Direct::Builtin("%SVREF-SET-3")),
    (
        CL,
        "%STRUCTURE-REF",
        3,
        Direct::Builtin("%%STRUCTURE-REF-3"),
    ),
    (
        CL,
        "%STRUCTURE-SET",
        4,
        Direct::Builtin("%%STRUCTURE-SET-4"),
    ),
    (CL, "%STRUCTURE-P", 2, Direct::Builtin("%%STRUCTURE-P-2")),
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
        let Some((_, _, _, direct)) = DIRECT_CALLS.iter().find(|(package, function, arity, _)| {
            *arity == values.len() && name.is_named(package, function)
        }) else {
            return Ok(None);
        };
        if f.env().lookup_function(name).is_some() {
            return Ok(None);
        }
        let steps = match direct {
            Direct::Prim(op) => vec![Step::Prim(op.clone())],
            Direct::Builtin(entry) => vec![Step::Builtin(entry)],
            Direct::StoreThroughThreeSubscripts => vec![Step::PackSubscripts, Step::StorePacked],
        };
        let mut value = ValueId(0);
        for step in steps {
            f.safepoint()?;
            let kind = match step {
                Step::Prim(op) => OpKind::Prim {
                    op,
                    args: values.to_vec(),
                    condition: None,
                },
                Step::Builtin(entry) => OpKind::Builtin {
                    name: entry.to_owned(),
                    args: values.to_vec(),
                    specialization: None,
                    specialization_disabled: self.specialization_disabled(),
                },
                Step::PackSubscripts => OpKind::Builtin {
                    name: "%PACK-SUBSCRIPTS-3".to_owned(),
                    args: values.iter().copied().skip(1).take(3).collect(),
                    specialization: None,
                    specialization_disabled: self.specialization_disabled(),
                },
                Step::StorePacked => OpKind::Builtin {
                    name: "%AREF-SET-PACKED-3".to_owned(),
                    args: values
                        .iter()
                        .take(1)
                        .copied()
                        .chain(std::iter::once(value))
                        .chain(values.iter().copied().skip(4).take(1))
                        .collect(),
                    specialization: None,
                    specialization_disabled: self.specialization_disabled(),
                },
            };
            value = f.one(kind, Ty::Word)?;
        }
        if self.preserve_multiple_values {
            f.none(OpKind::SetMultipleValues {
                values: vec![value],
            })?;
        }
        Ok(Some(value))
    }
}
