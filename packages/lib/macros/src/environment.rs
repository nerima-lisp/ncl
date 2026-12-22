//! Reading the lexical environment object a macro call receives.
//!
//! `ncl-compiler-front` builds the object: a list of `(kind name . definition)`
//! entries, innermost first, where `kind` is `:FUNCTION`, `:MACRO`, or
//! `:SYMBOL-MACRO`. A macro's definition is `(lambda-list . body)` and a symbol
//! macro's is `(expansion)`. `NIL` is the global environment.

use ncl_object::{
    HeapRootedWord, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    symbol_function, symbol_is_macro, symbol_name,
};

use crate::form::{list, symbol};
use crate::function_call::call_designator;

/// The innermost local definition of a name in the function namespace.
pub enum LocalOperator {
    /// An `flet` or `labels` function.
    Function,
    /// A `macrolet` macro.
    Macro {
        /// Its `(lambda-list . body)`.
        definition: Word,
        /// The entries outside its own.
        outer: Word,
    },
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
    /// The entries outside it.
    outer: Word,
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
                outer: cdr(ctx, environment.get())?,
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
                LocalOperator::Macro {
                    definition: entry.definition,
                    outer: entry.outer,
                }
            }
        }),
    )
}

/// Wrap `form` in the `macrolet` and `symbol-macrolet` definitions of the
/// entries in `outer`, so evaluating it sees them.
fn enclose(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    outer: Word,
    form: Word,
) -> Result<Word, ObjectError> {
    let outer = HeapRootedWord::new(ctx, outer)?;
    let result = HeapRootedWord::new(ctx, form)?;
    let macro_kind = keyword(ctx, runtime, "MACRO")?;
    let macro_kind = HeapRootedWord::new(ctx, macro_kind)?;
    let symbol_macro_kind = keyword(ctx, runtime, "SYMBOL-MACRO")?;
    let symbol_macro_kind = HeapRootedWord::new(ctx, symbol_macro_kind)?;
    while outer.get().is_cons() {
        let entry = car(ctx, outer.get())?;
        let kind = car(ctx, entry)?;
        let operator = if kind == macro_kind.get() {
            Some("MACROLET")
        } else if kind == symbol_macro_kind.get() {
            Some("SYMBOL-MACROLET")
        } else {
            None
        };
        if let Some(operator) = operator {
            // The rest of an entry is `(name . definition)`, one binding.
            let binding = cdr(ctx, entry)?;
            let bindings = list(ctx, runtime, &[binding])?;
            let bindings = HeapRootedWord::new(ctx, bindings)?;
            let operator = symbol(ctx, runtime, operator)?;
            let wrapped = list(ctx, runtime, &[operator, bindings.get(), result.get()])?;
            result.set(wrapped);
        }
        let next = cdr(ctx, outer.get())?;
        outer.set(next);
    }
    Ok(result.get())
}

/// Call the expander of a `macrolet` definition on `form`.
fn expand_local_macro(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    environment: &HeapRootedWord,
    definition: Word,
    outer: Word,
    form: &HeapRootedWord,
) -> Result<Word, ObjectError> {
    let definition = HeapRootedWord::new(ctx, definition)?;
    let outer = HeapRootedWord::new(ctx, outer)?;
    let name = car(ctx, form.get())?;
    let lambda_list = car(ctx, definition.get())?;
    let body = cdr(ctx, definition.get())?;
    let lambda = crate::defining::local_macro_lambda(ctx, runtime, name, lambda_list, body)?;
    let lambda = HeapRootedWord::new(ctx, lambda)?;
    let function = symbol(ctx, runtime, "FUNCTION")?;
    let function_form = list(ctx, runtime, &[function, lambda.get()])?;
    let function_form = enclose(ctx, runtime, outer.get(), function_form)?;
    let function_form = HeapRootedWord::new(ctx, function_form)?;
    let eval = symbol(ctx, runtime, "EVAL")?;
    let eval = symbol_function(ctx, eval)?;
    let expander = call_designator(
        ctx,
        runtime,
        eval,
        &[function_form.get()],
        &mut MultipleValues::new(),
    )?;
    call_designator(
        ctx,
        runtime,
        expander,
        &[form.get(), environment.get()],
        &mut MultipleValues::new(),
    )
}

/// Expand `form` once in `environment`, or `None` when it is not a macro form.
///
/// A symbol macro is found in `environment` only.
pub fn expand_once(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Word,
    environment: Word,
) -> Result<Option<Word>, ObjectError> {
    let form = HeapRootedWord::new(ctx, form)?;
    let environment = HeapRootedWord::new(ctx, environment)?;
    if !form.get().is_cons() {
        let found = find(
            ctx,
            runtime,
            environment.get(),
            form.get(),
            &["SYMBOL-MACRO"],
        )?;
        return found.map(|entry| car(ctx, entry.definition)).transpose();
    }
    let head = car(ctx, form.get())?;
    if symbol_name(ctx, head).is_err() {
        return Ok(None);
    }
    match local_operator(ctx, runtime, environment.get(), head)? {
        Some(LocalOperator::Function) => Ok(None),
        Some(LocalOperator::Macro { definition, outer }) => {
            expand_local_macro(ctx, runtime, &environment, definition, outer, &form).map(Some)
        }
        None => {
            let head = car(ctx, form.get())?;
            if !symbol_is_macro(ctx, head)? {
                return Ok(None);
            }
            let function = symbol_function(ctx, head)?;
            call_designator(
                ctx,
                runtime,
                function,
                &[form.get(), environment.get()],
                &mut MultipleValues::new(),
            )
            .map(Some)
        }
    }
}
