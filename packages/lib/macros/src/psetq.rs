use super::control::{args, bindings, form};
use crate::setf::store_place_prebound;
use crate::{PlaceRegistry, elements, expand_get_setf_expansion, fresh_symbol};
use ncl_object::{
    BuiltinArgs, HeapRootedWord, HeapRootedWords, MultipleValues, ObjectError, Runtime,
    ThreadContext, Word, symbol_name,
};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// Expand `(psetq {variable form}*)` to `PSETF`, which also assigns a variable
/// that names a symbol macro.
pub fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    input: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    let pairs = args(ctx, input.required(0)?)?;
    if !pairs.len().is_multiple_of(2) {
        return Err(ObjectError::TypeError);
    }
    for variable in pairs.iter().step_by(2) {
        symbol_name(ctx, variable.get())?;
    }
    let words = pairs.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    form(ctx, runtime, "PSETF", &words)
}

/// Expand `(multiple-value-setq (variable*) form)`.
///
/// The variables are places, as in `(setf (values variable*) form)`: the
/// subforms of every symbol macro among them are evaluated before `form`.
pub fn expand_multiple_value_setq(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    input: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    let environment = HeapRootedWord::new(ctx, input.get(1).unwrap_or(Word::NIL))?;
    let arguments = args(ctx, input.required(0)?)?;
    // check-added-lines: allow(index) exact-shape destructuring
    let [variable_list, value_form] = arguments.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let variables = elements(ctx, variable_list.get())?;
    let variables = HeapRootedWords::new(ctx, &variables)?;
    let places = PlaceRegistry::new(runtime).with_environment(&environment);
    let value_list = fresh_symbol(ctx, runtime)?;
    let value_list = HeapRootedWord::new(ctx, value_list)?;

    let mut names = HeapRootedWords::default();
    let mut forms = HeapRootedWords::default();
    let mut body = HeapRootedWords::default();
    for (index, variable) in variables.iter().enumerate() {
        symbol_name(ctx, variable.get())?;
        let value = nth(ctx, runtime, index, &value_list)?;
        let expansion = expand_get_setf_expansion(ctx, runtime, &places, variable.get())?;
        for (temporary, subform) in expansion
            .temporary_variables
            .iter()
            .zip(&expansion.value_forms)
        {
            names.push(ctx, *temporary)?;
            forms.push(ctx, *subform)?;
        }
        let store = store_place_prebound(ctx, runtime, &expansion, value.get())?;
        body.push(ctx, store)?;
    }
    let primary = nth(ctx, runtime, 0, &value_list)?;
    body.push(ctx, primary.get())?;

    let values = form(ctx, runtime, "MULTIPLE-VALUE-LIST", &[value_form.get()])?;
    names.push(ctx, value_list.get())?;
    forms.push(ctx, values)?;
    let pairs = names
        .iter()
        .zip(forms.iter())
        .map(|(name, form)| (name.get(), form.get()))
        .collect::<Vec<_>>();
    let binding_list = bindings(ctx, runtime, &pairs)?;
    let mut words = vec![binding_list];
    words.extend(body.iter().map(HeapRootedWord::get));
    form(ctx, runtime, "LET*", &words)
}

/// `(nth index value_list)`.
fn nth(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    index: usize,
    value_list: &HeapRootedWord,
) -> Result<HeapRootedWord> {
    let index = i64::try_from(index).map_err(|_| ObjectError::TypeError)?;
    let word = form(
        ctx,
        runtime,
        "NTH",
        &[Word::fixnum(index), value_list.get()],
    )?;
    HeapRootedWord::new(ctx, word)
}

#[cfg(test)]
#[path = "psetq/tests.rs"]
mod tests;
