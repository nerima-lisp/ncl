//! Reading the lexical environment object a macro call receives.
//!
//! `ncl-compiler-front` builds the object: a list of `(kind name . definition)`
//! entries, innermost first, where `kind` is `:FUNCTION`, `:MACRO`,
//! `:SYMBOL-MACRO`, or `:VARIABLE`. A macro's definition is its compiled expander
//! and a symbol macro's is `(expansion)`. A variable has an entry only where it
//! hides a symbol macro. `NIL` is the global environment.

use ncl_object::{
    HeapRootedWord, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    global_symbol_macro, symbol_function, symbol_is_constant, symbol_is_macro, symbol_is_special,
    symbol_name,
};

use crate::defining::quote;
use crate::form::{list, symbol};
use crate::function_call::call_designator;

/// The innermost local definition of a name in the function namespace.
pub enum LocalOperator {
    /// An `flet` or `labels` function.
    Function,
    /// A `macrolet` macro, with its compiled expander.
    Macro(Word),
}

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

/// The innermost entry found for a name.
struct Entry {
    /// The index of its kind among the kinds asked for.
    kind: usize,
    definition: Word,
}

/// Find the innermost entry for `name` whose kind is one of `kinds`.
fn find(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    environment: Word,
    name: Word,
    kinds: &[&str],
) -> Result<Option<Entry>, ObjectError> {
    if !environment.is_cons() {
        return Ok(None);
    }
    let environment = HeapRootedWord::new(ctx, environment)?;
    let name = HeapRootedWord::new(ctx, name)?;
    let mut keywords = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let word = keyword(ctx, runtime, kind)?;
        keywords.push(HeapRootedWord::new(ctx, word)?);
    }
    while environment.get().is_cons() {
        let entry = car(ctx, environment.get())?;
        let kind = car(ctx, entry)?;
        let tail = cdr(ctx, entry)?;
        if car(ctx, tail)? == name.get()
            && let Some(index) = keywords.iter().position(|word| word.get() == kind)
        {
            return Ok(Some(Entry {
                kind: index,
                definition: cdr(ctx, tail)?,
            }));
        }
        let next = cdr(ctx, environment.get())?;
        environment.set(next);
    }
    Ok(None)
}

/// The local function or macro that `name` names in `environment`.
pub fn local_operator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    environment: Word,
    name: Word,
) -> Result<Option<LocalOperator>, ObjectError> {
    Ok(
        find(ctx, runtime, environment, name, &["FUNCTION", "MACRO"])?.map(|entry| {
            if entry.kind == 0 {
                LocalOperator::Function
            } else {
                LocalOperator::Macro(entry.definition)
            }
        }),
    )
}

/// Whether the symbol `name` names a global variable or a constant, which a
/// global symbol macro cannot (CLHS `DEFINE-SYMBOL-MACRO`).
pub fn names_global_variable(ctx: &ThreadContext, name: Word) -> Result<bool, ObjectError> {
    Ok(symbol_is_special(ctx, name)? || symbol_is_constant(ctx, name)?)
}

/// A form that signals a `PROGRAM-ERROR` when it is evaluated.
pub fn program_error_form(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let condition = symbol(ctx, runtime, "PROGRAM-ERROR")?;
    let condition = quote(ctx, runtime, condition)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let operator = symbol(ctx, runtime, "ERROR")?;
    list(ctx, runtime, &[operator, condition.get()])
}

/// The expansion of the atom `form`, or `None` when it is not a symbol macro.
fn expand_symbol_macro(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: &HeapRootedWord,
    environment: Word,
) -> Result<Option<Word>, ObjectError> {
    if symbol_name(ctx, form.get()).is_err() {
        return Ok(None);
    }
    let kinds = ["SYMBOL-MACRO", "VARIABLE"];
    match find(ctx, runtime, environment, form.get(), &kinds)? {
        Some(entry) if entry.kind == 0 => car(ctx, entry.definition).map(Some),
        Some(_) => Ok(None),
        None => global_symbol_macro(ctx, runtime, form.get()),
    }
}

/// Expand `form` once in `environment`, or `None` when it is not a macro form.
pub fn expand_once(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Word,
    environment: Word,
) -> Result<Option<Word>, ObjectError> {
    let form = HeapRootedWord::new(ctx, form)?;
    let environment = HeapRootedWord::new(ctx, environment)?;
    if !form.get().is_cons() {
        return expand_symbol_macro(ctx, runtime, &form, environment.get());
    }
    let head = car(ctx, form.get())?;
    if symbol_name(ctx, head).is_err() {
        return Ok(None);
    }
    let expander = match local_operator(ctx, runtime, environment.get(), head)? {
        Some(LocalOperator::Function) => return Ok(None),
        Some(LocalOperator::Macro(expander)) => expander,
        None => {
            let head = car(ctx, form.get())?;
            if !symbol_is_macro(ctx, head)? {
                return Ok(None);
            }
            symbol_function(ctx, head)?
        }
    };
    call_designator(
        ctx,
        runtime,
        expander,
        &[form.get(), environment.get()],
        &mut MultipleValues::new(),
    )
    .map(Some)
}
