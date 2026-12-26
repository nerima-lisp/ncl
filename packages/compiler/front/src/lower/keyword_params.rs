//! Matching the arguments of a call with the `&key` parameters of its lambda.

use ncl_ir::{BlockId, Compare, Constant, ValueId};

use crate::lambda_list::{KeyParam, LambdaList};

use super::super::super::error::LowerError;
use super::super::super::function::FunctionLowerer;
use super::super::Context;
use super::{
    Argument, argument_count, argument_params, branch, jump, load_argument, runtime_helper,
    supplied_count,
};

/// The most `&key` parameters whose arguments are compared in line.
const INLINE_KEYWORDS: usize = 8;
/// The most keyword-value pairs of one call that are compared in line.
const INLINE_PAIRS: usize = 4;
/// The parameters that `LoadArg` can address.
const ADDRESSABLE_PARAMETERS: usize = 256;

impl Context<'_> {
    /// Match the keyword arguments of a call against `list`, whose first
    /// `pairs` pairs are declared parameters. A call that passes more pairs,
    /// an odd argument, or anything but the keywords of `list` is left to the
    /// runtime helpers, which decide whether it is an error.
    pub(super) fn match_keywords(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        pairs: usize,
    ) -> Result<Vec<Argument>, LowerError> {
        let positional = list.required.len() + list.optional.len();
        let argc = supplied_count(f)?;
        let absent = f.nil()?;
        let entry = f.current_block();
        let matched = list
            .keys
            .iter()
            .map(|_| (f.fresh_value(), f.fresh_value()))
            .collect::<Vec<_>>();
        let merge = self.block(f, argument_params(&matched));
        let listed = self.block(f, Vec::new());
        self.find_listed_keywords(f, list, merge)?;
        let none = self.block(f, Vec::new());
        jump(f, none, merge, &vec![(absent, absent); list.keys.len()])?;

        let some = self.block(f, Vec::new());
        let keywords = list
            .keys
            .iter()
            .map(|key| f.symbol_value_word(&key.keyword))
            .collect::<Result<Vec<_>, _>>()?;
        let supplied = (0..pairs)
            .map(|pair| {
                let indicator = 1 + positional + 2 * pair;
                load_argument(f, indicator)
                    .and_then(|word| load_argument(f, indicator + 1).map(|value| (word, value)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        branch_on_count(f, entry, (Compare::Le, argc, positional), none, some)?;
        let lookup = self.block(f, Vec::new());
        self.look_up_keywords(f, &keywords, &supplied, absent, merge)?;

        // The pairs of a call are checked from its last one down to the first.
        let mut accepted = lookup;
        let mut current = some;
        for (pair, (indicator, _)) in supplied.iter().enumerate() {
            let check = self.block(f, Vec::new());
            self.check_indicator(f, *indicator, &keywords, accepted, listed)?;
            accepted = check;
            let next = if pair + 1 == pairs {
                listed
            } else {
                self.block(f, Vec::new())
            };
            let count = positional + 2 * (pair + 1);
            branch_on_count(f, current, (Compare::Eq, argc, count), check, next)?;
            current = next;
        }
        f.position(merge).map(|()| matched)
    }

    /// Leave the current block for `accepted` when `indicator` is one of
    /// `keywords`, and for `rejected` otherwise.
    fn check_indicator(
        &mut self,
        f: &mut FunctionLowerer,
        indicator: ValueId,
        keywords: &[ValueId],
        accepted: BlockId,
        rejected: BlockId,
    ) -> Result<(), LowerError> {
        let mut current = f.current_block();
        for keyword in keywords {
            let next = self.block(f, Vec::new());
            let same = (Compare::Eq, indicator, *keyword);
            branch(f, current, same, accepted, next)?;
            current = next;
        }
        jump(f, current, rejected, &[])
    }

    /// Leave the current block for `merge` with the leftmost of the `supplied`
    /// pairs that has each keyword. No keyword is `nil`, the indicator of a
    /// pair that the call did not pass.
    fn look_up_keywords(
        &mut self,
        f: &mut FunctionLowerer,
        keywords: &[ValueId],
        supplied: &[(ValueId, ValueId)],
        absent: ValueId,
        merge: BlockId,
    ) -> Result<(), LowerError> {
        let present = f.word_constant(Constant::T)?;
        let mut current = f.current_block();
        let mut arguments = Vec::with_capacity(keywords.len());
        for keyword in keywords {
            let argument = (f.fresh_value(), f.fresh_value());
            let resolved = self.block(f, argument_params(&[argument]));
            for (indicator, value) in supplied {
                let found = self.block(f, Vec::new());
                jump(f, found, resolved, &[(*value, present)])?;
                let next = self.block(f, Vec::new());
                let same = (Compare::Eq, *indicator, *keyword);
                branch(f, current, same, found, next)?;
                current = next;
            }
            jump(f, current, resolved, &[(absent, absent)])?;
            current = resolved;
            arguments.push(argument);
        }
        jump(f, current, merge, &arguments)
    }

    /// Leave the current block for `merge` with the keyword arguments that the
    /// runtime helpers find, after they accepted the call.
    fn find_listed_keywords(
        &self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        merge: BlockId,
    ) -> Result<(), LowerError> {
        let rest = Self::make_rest_list(f, list)?;
        self.check_keywords(f, list, rest)?;
        let arguments = list
            .keys
            .iter()
            .map(|key| self.find_keyword(f, key, rest))
            .collect::<Result<Vec<_>, _>>()?;
        let end = f.current_block();
        jump(f, end, merge, &arguments)
    }

    /// Signal `program-error` unless `rest` is a keyword list that `list` accepts.
    pub(super) fn check_keywords(
        &self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        rest: ValueId,
    ) -> Result<(), LowerError> {
        let allow_other_keys = if list.allow_other_keys {
            f.word_constant(Constant::T)
        } else {
            f.nil()
        }?;
        let disabled = self.specialization_disabled();
        let nil = f.nil()?;
        let allowed = list.keys.iter().rev().try_fold(nil, |allowed, key| {
            let keyword = f.symbol_value_word(&key.keyword)?;
            runtime_helper(f, "CONS", vec![keyword, allowed], disabled)
        })?;
        let args = vec![rest, allow_other_keys, allowed];
        runtime_helper(f, "check-keywords", args, disabled).map(|_| ())
    }

    pub(super) fn find_keyword(
        &self,
        f: &mut FunctionLowerer,
        key: &KeyParam,
        rest: ValueId,
    ) -> Result<Argument, LowerError> {
        let disabled = self.specialization_disabled();
        let keyword = f.symbol_value_word(&key.keyword)?;
        let value = runtime_helper(f, "keyword-value", vec![rest, keyword], disabled)?;
        runtime_helper(f, "keyword-supplied-p", vec![rest, keyword], disabled)
            .map(|supplied| (value, supplied))
    }
}

/// How many keyword-value pairs a lambda takes as declared parameters after its
/// positional ones, or `None` when only the runtime helpers match its keywords:
/// a `&rest` parameter needs the argument list anyway, and a parameter past the
/// last argument holds `nil`, which must not look like a supplied keyword.
pub(super) fn inline_keyword_pairs(list: &LambdaList) -> Option<usize> {
    let pairs = list.keys.len().min(INLINE_PAIRS);
    let parameters = 1 + list.required.len() + list.optional.len() + 2 * pairs;
    (pairs > 0
        && list.rest.is_none()
        && list.keys.len() <= INLINE_KEYWORDS
        && parameters <= ADDRESSABLE_PARAMETERS
        && !list
            .keys
            .iter()
            .any(|key| key.keyword.is_common_lisp("NIL")))
    .then_some(pairs)
}

/// [`branch`] on how an `I64` argument count compares with a constant.
fn branch_on_count(
    f: &mut FunctionLowerer,
    from: BlockId,
    (op, argc, count): (Compare, ValueId, usize),
    holds: BlockId,
    fails: BlockId,
) -> Result<(), LowerError> {
    f.position(from)?;
    let count = argument_count(f, count)?;
    branch(f, from, (op, argc, count), holds, fails)
}
