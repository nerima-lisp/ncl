//! Lambda parameter and capture binding for the IR v2 path.

use ncl_ir::{BlockId, Compare, Constant, Convert, OpKind, Param, Terminator, Ty, ValueId};

use crate::ast::{Expr, LambdaExpr};
use crate::lambda_list::{KeyParam, LambdaList, ParamName};
use crate::symbols::SymbolRef;

use super::super::capture;
use super::super::env::Slot;
use super::super::error::LowerError;
use super::super::function::FunctionLowerer;
use super::Context;
use super::dynamic_binding::{DynamicBinding, special_names};

#[path = "keyword_params.rs"]
mod keyword_params;
use keyword_params::inline_keyword_pairs;

/// The value of a parameter and whether an argument supplied it, both `Word`s.
type Argument = (ValueId, ValueId);
/// An operator with its left and right operands.
type Comparison = (Compare, ValueId, ValueId);

/// How the parameters of one lambda are being bound.
struct Parameters {
    analysis: capture::Analysis,
    specials: Vec<SymbolRef>,
    /// The dynamic bindings of special parameters, outermost first.
    open: Vec<DynamicBinding>,
}

impl Context<'_> {
    /// Bind the parameters of `lambda` and lower its body into `f`, which was
    /// opened by [`open_lambda`](super::lambda_entry::open_lambda). A special
    /// parameter is dynamically bound as soon as it has its value, so a later
    /// initialization form sees it.
    pub(super) fn lower_lambda_body(
        &mut self,
        f: &mut FunctionLowerer,
        lambda: &LambdaExpr,
    ) -> Result<(), LowerError> {
        let list = &lambda.lambda_list;
        let mut parameters = Parameters {
            analysis: analyze_lambda(lambda),
            specials: special_names(&lambda.declarations),
            open: Vec::new(),
        };
        self.bind_required(f, list, 1, &mut parameters)?;
        self.bind_optional(f, list, 1, &mut parameters)?;
        self.bind_rest_and_keys(f, list, &mut parameters)?;
        self.bind_aux(f, list, &mut parameters)?;
        self.push_declarations(&lambda.declarations);
        let value = if f.is_terminated() {
            f.fresh_value()
        } else {
            self.lower_body_declaring(f, &parameters.specials, &lambda.body)?
        };
        parameters
            .open
            .iter()
            .rev()
            .try_fold(value, |value, binding| {
                self.close_dynamic_binding(f, binding, value)
            })
            .and_then(|value| {
                self.pop_declarations();
                if f.is_terminated() {
                    Ok(())
                } else {
                    f.return_value(value)
                }
            })
    }

    fn bind_parameter(
        &mut self,
        f: &mut FunctionLowerer,
        name: &SymbolRef,
        value: ValueId,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        if parameters.specials.contains(name) {
            self.open_dynamic_binding(f, name, value)
                .map(|binding| parameters.open.push(binding))
        } else {
            bind_let(f, name, value, &parameters.analysis)
        }
    }

    fn bind_required(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        base: usize,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        let names = list
            .required
            .iter()
            .map(param_name)
            .collect::<Result<Vec<_>, _>>()?;
        for (offset, name) in names.iter().enumerate() {
            let loaded = load_argument(f, base + offset)?;
            self.bind_parameter(f, name, loaded, parameters)?;
        }
        self.push_declarations_shadowing(&[], &names);
        Ok(())
    }

    fn bind_optional(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        base: usize,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        for (offset, optional) in list.optional.iter().enumerate() {
            let position = list.required.len() + offset;
            let value = load_argument(f, base + position)?;
            let argc = supplied_count(f)?;
            let threshold = argument_count(f, position + 1)?;
            let supplied = (Compare::Ge, argc, threshold);
            let argument = self.supply_default(f, supplied, value, optional.default.as_ref())?;
            let names = (&optional.name, optional.supplied_p.as_ref());
            self.bind_supplied(f, names, argument, parameters)?;
        }
        Ok(())
    }

    /// The argument of a parameter, which is `value` if the comparison
    /// `supplied` holds and the value of `default` otherwise.
    fn supply_default(
        &mut self,
        f: &mut FunctionLowerer,
        supplied: Comparison,
        value: ValueId,
        default: Option<&Expr>,
    ) -> Result<Argument, LowerError> {
        let present = f.word_constant(Constant::T)?;
        let absent = f.nil()?;
        let start = f.current_block();
        let argument = (f.fresh_value(), f.fresh_value());
        let given = self.block(f, Vec::new());
        let missing = self.block(f, Vec::new());
        let merge = self.block(f, argument_params(&[argument]));
        branch(f, start, supplied, given, missing)?;
        jump(f, given, merge, &[(value, present)])?;
        f.position(missing)?;
        let value = default.map_or(Ok(absent), |form| self.lower_expr(f, form))?;
        if !f.is_terminated() {
            let end = f.current_block();
            jump(f, end, merge, &[(value, absent)])?;
        }
        f.position(merge).map(|()| argument)
    }

    /// Bind a parameter and its supplied-p variable, if it has one.
    fn bind_supplied(
        &mut self,
        f: &mut FunctionLowerer,
        (name, supplied_p): (&ParamName, Option<&ParamName>),
        (value, supplied): Argument,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        let name = param_name(name)?;
        self.bind_parameter(f, &name, value, parameters)?;
        let mut shadowed = vec![name];
        if let Some(supplied_p) = supplied_p {
            let supplied_name = param_name(supplied_p)?;
            self.bind_parameter(f, &supplied_name, supplied, parameters)?;
            shadowed.push(supplied_name);
        }
        self.push_declarations_shadowing(&[], &shadowed);
        Ok(())
    }

    fn bind_rest_and_keys(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        if let Some(pairs) = inline_keyword_pairs(list) {
            let arguments = self.match_keywords(f, list, pairs)?;
            return list
                .keys
                .iter()
                .zip(arguments)
                .try_for_each(|(key, argument)| self.bind_key(f, key, argument, parameters));
        }
        let takes_keywords = list.key_section || !list.keys.is_empty();
        if list.rest.is_none() && !takes_keywords {
            return Ok(());
        }
        let rest = Self::make_rest_list(f, list)?;
        if let Some(rest_name) = &list.rest {
            let rest_name = param_name(rest_name)?;
            self.bind_parameter(f, &rest_name, rest, parameters)?;
            self.push_declarations_shadowing(&[], std::slice::from_ref(&rest_name));
        }
        if takes_keywords {
            self.check_keywords(f, list, rest)?;
            for key in &list.keys {
                let argument = self.find_keyword(f, key, rest)?;
                self.bind_key(f, key, argument, parameters)?;
            }
        }
        Ok(())
    }

    fn bind_key(
        &mut self,
        f: &mut FunctionLowerer,
        key: &KeyParam,
        (value, supplied): Argument,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        let nil = f.nil()?;
        let supplied = (Compare::Ne, supplied, nil);
        let argument = self.supply_default(f, supplied, value, key.default.as_ref())?;
        let names = (&key.name, key.supplied_p.as_ref());
        self.bind_supplied(f, names, argument, parameters)
    }

    fn bind_aux(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        for aux in &list.aux {
            let value = match aux.default.as_ref() {
                Some(form) => self.lower_expr(f, form)?,
                None => f.nil()?,
            };
            if f.is_terminated() {
                return Ok(());
            }
            let name = param_name(&aux.name)?;
            self.bind_parameter(f, &name, value, parameters)?;
            self.push_declarations_shadowing(&[], std::slice::from_ref(&name));
        }
        Ok(())
    }

    fn make_rest_list(f: &mut FunctionLowerer, list: &LambdaList) -> Result<ValueId, LowerError> {
        let start = Self::argc(f, list.required.len() + list.optional.len())?;
        let argc = load_argument(f, 0)?;
        runtime_helper(f, "make-rest-list", vec![argc, start], false)
    }
}

/// Analyze every form of a lambda that can see its parameters.
fn analyze_lambda(lambda: &LambdaExpr) -> capture::Analysis {
    let list = &lambda.lambda_list;
    let forms = list
        .optional
        .iter()
        .filter_map(|optional| optional.default.as_ref())
        .chain(list.keys.iter().filter_map(|key| key.default.as_ref()))
        .chain(list.aux.iter().filter_map(|aux| aux.default.as_ref()))
        .chain(&lambda.body)
        .cloned()
        .collect::<Vec<_>>();
    capture::analyze(&forms)
}

fn param_name(name: &ParamName) -> Result<SymbolRef, LowerError> {
    match name {
        ParamName::Symbol(symbol) => Ok(symbol.clone()),
        ParamName::Pattern(_) => Err(LowerError::UnsupportedLambdaList {
            feature: "destructuring parameter",
        }),
    }
}

pub(super) fn lambda_params(list: &LambdaList) -> Result<Vec<Param>, LowerError> {
    let mut params = vec![Param {
        name: "argc".to_owned(),
        ty: Ty::Word,
    }];
    let optional = list.optional.iter().map(|optional| &optional.name);
    for name in list.required.iter().chain(optional) {
        params.push(Param {
            name: param_name(name)?.name,
            ty: Ty::Word,
        });
    }
    let keyword_words = inline_keyword_pairs(list).map_or(0, |pairs| 2 * pairs);
    params.extend((0..keyword_words).map(|index| Param {
        name: format!("keyword-argument-{index}"),
        ty: Ty::Word,
    }));
    Ok(params)
}

fn argument_count(f: &mut FunctionLowerer, count: usize) -> Result<ValueId, LowerError> {
    f.fixnum(i64::try_from(count).map_err(|_| LowerError::Ir {
        detail: "argument count does not fit i64".to_owned(),
    })?)
}

/// The number of arguments of the call, as an `I64`.
fn supplied_count(f: &mut FunctionLowerer) -> Result<ValueId, LowerError> {
    let value = load_argument(f, 0)?;
    let op = Convert::WordToI64;
    f.one(OpKind::Convert { op, value }, Ty::I64)
}

fn load_argument(f: &mut FunctionLowerer, index: usize) -> Result<ValueId, LowerError> {
    let index = param_index(index)?;
    f.one(OpKind::LoadArg { index }, Ty::Word)
}

fn runtime_helper(
    f: &mut FunctionLowerer,
    name: &str,
    args: Vec<ValueId>,
    specialization_disabled: bool,
) -> Result<ValueId, LowerError> {
    f.safepoint()?;
    f.one(
        OpKind::Builtin {
            name: name.to_owned(),
            args,
            specialization: None,
            specialization_disabled,
        },
        Ty::Word,
    )
}

/// The parameters of a block that takes `arguments` from [`jump`].
fn argument_params(arguments: &[Argument]) -> Vec<(Ty, ValueId)> {
    arguments
        .iter()
        .flat_map(|(value, supplied)| [(Ty::Word, *value), (Ty::Word, *supplied)])
        .collect()
}

/// End the block `from` with a jump that passes `arguments` to `target`.
fn jump(
    f: &mut FunctionLowerer,
    from: BlockId,
    target: BlockId,
    arguments: &[Argument],
) -> Result<(), LowerError> {
    let args = arguments
        .iter()
        .flat_map(|(value, supplied)| [*value, *supplied])
        .collect();
    f.position(from)?;
    f.terminate(Terminator::Jump { target, args })
}

/// End the block `from` with a branch to `holds` or `fails` by the comparison.
fn branch(
    f: &mut FunctionLowerer,
    from: BlockId,
    (op, left, right): Comparison,
    holds: BlockId,
    fails: BlockId,
) -> Result<(), LowerError> {
    f.position(from)?;
    let condition = f.one(OpKind::Compare { op, left, right }, Ty::Bool)?;
    f.terminate(Terminator::Branch {
        condition,
        then_target: holds,
        then_args: Vec::new(),
        else_target: fails,
        else_args: Vec::new(),
    })
}

pub(super) fn bind_captures(
    f: &mut FunctionLowerer,
    captures: &[super::super::lambda::Capture],
) -> Result<(), LowerError> {
    for (index, (name, slot)) in captures.iter().enumerate() {
        let capture = param_index(index)?;
        let loaded = f.one(OpKind::LoadCapture { index: capture }, Ty::Word)?;
        match slot {
            Slot::Value(_) => f.env().bind_variable(name.clone(), Slot::Value(loaded)),
            Slot::Cell(_) => f.env().bind_variable(name.clone(), Slot::Cell(loaded)),
        }
    }
    Ok(())
}

pub(super) fn bind_let(
    f: &mut FunctionLowerer,
    name: &SymbolRef,
    value: ValueId,
    analysis: &capture::Analysis,
) -> Result<(), LowerError> {
    if analysis.needs_cell(name) {
        let cell = f.one(OpKind::MakeValueCell { value }, Ty::Word)?;
        f.env().bind_variable(name.clone(), Slot::Cell(cell));
    } else {
        f.env().bind_variable(name.clone(), Slot::Value(value));
    }
    Ok(())
}

fn param_index(index: usize) -> Result<u8, LowerError> {
    u8::try_from(index).map_err(|_| LowerError::Ir {
        detail: "parameter index exceeds 255".to_owned(),
    })
}
