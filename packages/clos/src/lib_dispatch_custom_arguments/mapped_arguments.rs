//! The forms that the variables of `:ARGUMENTS` are bound to.

use super::super::lib_dispatch_custom::{
    argument_nth_form, argument_optional_supplied_form, make_form,
};
use super::super::{COMMON_LISP, ObjectError, Runtime, Scope, dispatch_push_handle, gensym};
use super::OptionalArgument;

/// The forms collected for the variables of an `:ARGUMENTS` lambda list.
pub struct MappedCustomArguments<'ctx> {
    /// The arguments of the builder: the form each `:ARGUMENTS` variable is bound to.
    pub forms: ncl_object::HandleVec<'ctx>,
    /// `LET*` bindings the effective method evaluates first. `forms` refers to their variables.
    pub value_bindings: ncl_object::HandleVec<'ctx>,
    /// The indicators and supplied-p forms of the optional parameters.
    pub optional_supplied: ncl_object::HandleVec<'ctx>,
    /// Each variable so far with its form.
    pub bindings: Vec<(ncl_object::Handle<'ctx>, ncl_object::Handle<'ctx>)>,
}

impl<'ctx> MappedCustomArguments<'ctx> {
    pub fn new(scope: &mut Scope<'ctx>) -> Self {
        Self {
            forms: scope.root_many(&[]),
            value_bindings: scope.root_many(&[]),
            optional_supplied: scope.root_many(&[]),
            bindings: Vec::new(),
        }
    }
}

/// Returns the value form and the supplied-p form of an optional parameter that corresponds to the
/// argument at `position`.
///
/// An init form runs once per call that omits the argument, with the preceding parameters bound to
/// their values, so its value is bound to a fresh variable in `mapped.value_bindings`.
pub fn corresponding_optional_forms<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    arguments_symbol: ncl_object::Handle<'ctx>,
    position: usize,
    parameter: OptionalArgument<'ctx>,
    whole: Option<ncl_object::Handle<'ctx>>,
    mapped: &mut MappedCustomArguments<'ctx>,
) -> Result<(ncl_object::Handle<'ctx>, ncl_object::Handle<'ctx>), ObjectError> {
    let supplied = argument_optional_supplied_form(scope, runtime, arguments_symbol, position)?;
    let value = argument_nth_form(scope, runtime, arguments_symbol, position)?;
    let Some(init_form) = parameter.init_form else {
        return Ok((value, supplied));
    };
    let mut preceding = scope.root_many(&[]);
    let whole = whole.map(|variable| (variable, arguments_symbol));
    for (variable, form) in whole.into_iter().chain(mapped.bindings.iter().copied()) {
        let binding = make_form(scope, runtime, &<[_; 2]>::from((variable, form)))?;
        dispatch_push_handle(scope, &mut preceding, binding);
    }
    let default = bind_values(scope, runtime, &preceding, init_form)?;
    let if_symbol = scope.intern(runtime, COMMON_LISP, "IF")?;
    let form = make_form(scope, runtime, &[if_symbol, supplied, value, default])?;
    let variable = gensym(scope, runtime)?;
    let binding = make_form(scope, runtime, &[variable, form])?;
    dispatch_push_handle(scope, &mut mapped.value_bindings, binding);
    Ok((variable, supplied))
}

/// Builds `(LET* bindings body)`, or `body` when there are no bindings.
pub fn bind_values<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    bindings: &ncl_object::HandleVec<'ctx>,
    body: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    if bindings.is_empty() {
        return Ok(body);
    }
    let bindings = scope.make_list(runtime, bindings)?;
    let let_star = scope.intern(runtime, COMMON_LISP, "LET*")?;
    make_form(scope, runtime, &[let_star, bindings, body])
}
