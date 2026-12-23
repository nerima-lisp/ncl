//! The entry of every lambda: its signature and its argument-count check.

use ncl_ir::{BlockId, Compare, Convert, FunctionId, OpKind, Terminator, Ty};

use crate::lambda_list::LambdaList;

use super::super::error::LowerError;
use super::super::function::FunctionLowerer;
use super::Context;
use super::params::lambda_params;

/// Open the function of a lambda, positioned where its argument count is
/// already known to fit `list`. Nothing may bind a parameter before this.
pub(super) fn open_lambda(
    id: FunctionId,
    list: &LambdaList,
) -> Result<FunctionLowerer, LowerError> {
    let params = lambda_params(list)?;
    let mut f = FunctionLowerer::new(id, format!("lambda-{id:?}"), params, vec![Ty::Word]);
    check_argument_count(&mut f, list)?;
    Ok(f)
}

fn check_argument_count(f: &mut FunctionLowerer, list: &LambdaList) -> Result<(), LowerError> {
    let minimum = list.required.len();
    let maximum = (list.rest.is_none() && !list.accepts_keywords())
        .then(|| minimum + list.optional.len());
    // Only the comparisons whose result can vary.
    let below = (minimum > 0 && maximum != Some(minimum)).then_some((Compare::Lt, minimum));
    let above = maximum.map(|maximum| {
        let op = if maximum == minimum {
            Compare::Ne
        } else {
            Compare::Gt
        };
        (op, maximum)
    });
    if below.is_none() && above.is_none() {
        return Ok(());
    }
    let mut current: BlockId = f.current_block();
    let reject = f.create_block(Vec::new());
    for (op, bound) in below.into_iter().chain(above) {
        let next = f.create_block(Vec::new());
        f.position(current)?;
        branch_to_reject(f, op, bound, reject, next)?;
        current = next;
    }
    f.position(reject)?;
    signal_wrong_argument_count(f, minimum, maximum)?;
    f.position(current)
}

/// Leave the current block for `reject` when `argc op bound` holds.
fn branch_to_reject(
    f: &mut FunctionLowerer,
    op: Compare,
    bound: usize,
    reject: BlockId,
    accept: BlockId,
) -> Result<(), LowerError> {
    let argc_word = f.one(OpKind::LoadArg { index: 0 }, Ty::Word)?;
    let argc = f.one(
        OpKind::Convert {
            op: Convert::WordToI64,
            value: argc_word,
        },
        Ty::I64,
    )?;
    let bound = f.fixnum(i64::try_from(bound).map_err(|_| LowerError::Ir {
        detail: "argument count does not fit i64".to_owned(),
    })?)?;
    let rejected = f.one(
        OpKind::Compare {
            op,
            left: argc,
            right: bound,
        },
        Ty::Bool,
    )?;
    f.terminate(Terminator::Branch {
        condition: rejected,
        then_target: reject,
        then_args: Vec::new(),
        else_target: accept,
        else_args: Vec::new(),
    })
}

/// Signal `program-error`. The `Return` keeps a signal that returns normally
/// from reaching the body.
fn signal_wrong_argument_count(
    f: &mut FunctionLowerer,
    minimum: usize,
    maximum: Option<usize>,
) -> Result<(), LowerError> {
    f.safepoint()?;
    let minimum = Context::argc(f, minimum)?;
    let maximum = match maximum {
        Some(maximum) => Context::argc(f, maximum)?,
        None => f.nil()?,
    };
    f.one(
        OpKind::Builtin {
            name: "wrong-argument-count".to_owned(),
            args: vec![minimum, maximum],
            specialization: None,
            specialization_disabled: false,
        },
        Ty::Word,
    )?;
    let nil = f.nil()?;
    f.return_value(nil)
}
