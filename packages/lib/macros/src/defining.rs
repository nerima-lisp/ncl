//! Expanders for Common Lisp definition forms.
//!
//! These expanders lower definitions to ordinary forms so the evaluator
//! performs the definition through the runtime-owned generalized places.
#![expect(
    clippy::redundant_pub_crate,
    reason = "items stay crate-visible; workspace will enable unreachable_pub, which conflicts with this nursery lint"
)]

use ncl_object::{
    HeapRootedWord, HeapRootedWords, LispError, ObjectError, ProgramError, Runtime, ThreadContext,
    Word, set_symbol_constant, set_symbol_special,
};
use ncl_types::lambda_body::{LambdaBodyElement, LambdaBodyPrefix, split_lambda_body_prefix};

use crate::form::{elements, list, symbol};

mod defmacro_like;
mod defsetf;
mod deftype;
mod deftype_lambda_list;
mod expander_lambda;
mod macro_definition;
use defmacro_like::defmacro_like;
use defsetf::defsetf;
use expander_lambda::block_expander_lambda;
pub use expander_lambda::local_macro_lambda;
mod setf_expander;
use deftype::deftype;
use macro_definition::{
    MacroParameters, finish_function_definition, macro_function_definition, macro_function_lambda,
};
use setf_expander::define_setf_expander;

const DEFINITION_PROPERTY: &str = "NCL::DEFINITION";
const DEFTYPE_PROPERTY: &str = "NCL::DEFTYPE-EXPANDER";
#[cfg(test)]
type DefinitionCallback = fn(
    &Runtime,
    &mut ThreadContext,
    &[Word],
    &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError>;

#[cfg(test)]
fn callback_for(name: &str) -> Option<DefinitionCallback> {
    Some(match name {
        "DEFUN" => defun,
        "DEFMACRO" => defmacro,
        "DEFVAR" => defvar,
        "DEFPARAMETER" => defparameter,
        "DEFTYPE" => deftype,
        "DEFCONSTANT" => defconstant,
        "DEFINE-SYMBOL-MACRO" => define_symbol_macro,
        "DEFINE-COMPILER-MACRO" => define_compiler_macro,
        "DEFSETF" => defsetf,
        "DEFINE-SETF-EXPANDER" => define_setf_expander,
        _ => return None,
    })
}

/// Return the callback for a definition macro, if `name` is one of ours.
pub(crate) fn form_elements(ctx: &mut ThreadContext, form: Word) -> Result<Vec<Word>, ObjectError> {
    elements(ctx, form)
}

pub(crate) fn required(elements: &[Word], index: usize) -> Result<Word, ObjectError> {
    elements.get(index).copied().ok_or(ObjectError::TypeError)
}

fn ensure_symbol(ctx: &ThreadContext, value: Word) -> Result<Word, ObjectError> {
    ncl_object::symbol_name(ctx, value).map(|_| value)
}

pub(crate) fn ensure_form_operator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    parts: &[Word],
    name: &str,
) -> Result<(), ObjectError> {
    let mut actual = required(parts, 0)?;
    ncl_object::with_root(ctx, &mut actual, |ctx, actual| {
        if actual.get() != symbol(ctx, runtime, name)? {
            return Err(ObjectError::TypeError);
        }
        Ok(())
    })
}

fn ensure_list(ctx: &mut ThreadContext, value: Word) -> Result<(), ObjectError> {
    elements(ctx, value).map(|_| ())
}

pub(crate) fn quote(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut value: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_root(ctx, &mut value, |ctx, value| {
        let mut quote = symbol(ctx, runtime, "QUOTE")?;
        ncl_object::with_root(ctx, &mut quote, |ctx, quote| {
            list(ctx, runtime, &[quote.get(), value.get()])
        })
    })
}

fn progn_with_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    operation: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, &[name, operation], |ctx, roots| {
        let mut progn = symbol(ctx, runtime, "PROGN")?;
        ncl_object::with_root(ctx, &mut progn, |ctx, progn| {
            let mut quoted_name = quote(
                ctx,
                runtime,
                roots.first().ok_or(ObjectError::TypeError)?.get(),
            )?;
            ncl_object::with_root(ctx, &mut quoted_name, |ctx, quoted_name| {
                list(
                    ctx,
                    runtime,
                    &[
                        progn.get(),
                        roots.get(1).ok_or(ObjectError::TypeError)?.get(),
                        quoted_name.get(),
                    ],
                )
            })
        })
    })
}

fn lambda_body_prefix(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    body: &[HeapRootedWord],
) -> Result<LambdaBodyPrefix, ObjectError> {
    let mut declaration = symbol(ctx, runtime, "DECLARE")?;
    ncl_object::with_root(ctx, &mut declaration, |ctx, declaration| {
        let mut elements = Vec::with_capacity(body.len());
        for form in body {
            let word = form.get();
            let element = if word.is_cons() && ncl_object::car(ctx, word)? == declaration.get() {
                LambdaBodyElement::Declaration
            } else if matches!(
                ncl_object::classify_object(ctx, word),
                ncl_object::ObjectRef::String(_)
            ) {
                LambdaBodyElement::String
            } else {
                LambdaBodyElement::Form
            };
            elements.push(element);
        }
        Ok(split_lambda_body_prefix(&elements))
    })
}

fn function_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &HeapRootedWord,
    block_name: &HeapRootedWord,
    accessor: &str,
    lambda_list: &HeapRootedWord,
    body: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let body_prefix = lambda_body_prefix(ctx, runtime, body)?;
    let (preserved_body, block_body) = body.split_at(body_prefix.len());
    let mut lambda_symbol = symbol(ctx, runtime, "LAMBDA")?;
    ncl_object::with_root(ctx, &mut lambda_symbol, |ctx, lambda_symbol| {
        let mut block_symbol = symbol(ctx, runtime, "BLOCK")?;
        ncl_object::with_root(ctx, &mut block_symbol, |ctx, block_symbol| {
            let mut block_elements = Vec::with_capacity(block_body.len() + 2);
            block_elements.push(block_symbol.get());
            block_elements.push(block_name.get());
            block_elements.extend(block_body.iter().map(HeapRootedWord::get));
            let mut block = list(ctx, runtime, &block_elements)?;
            ncl_object::with_root(ctx, &mut block, |ctx, block| {
                let mut lambda_elements = Vec::with_capacity(preserved_body.len() + 3);
                lambda_elements.push(lambda_symbol.get());
                lambda_elements.push(lambda_list.get());
                lambda_elements.extend(preserved_body.iter().map(HeapRootedWord::get));
                lambda_elements.push(block.get());
                let lambda = list(ctx, runtime, &lambda_elements)?;
                finish_function_definition(ctx, runtime, name.get(), accessor, lambda)
            })
        })
    })
}

fn property_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    property: &str,
    value: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, &[name, value], |ctx, roots| {
        let mut get_symbol = symbol(ctx, runtime, "GET")?;
        ncl_object::with_root(ctx, &mut get_symbol, |ctx, get_symbol| {
            let mut quoted_name = quote(
                ctx,
                runtime,
                roots.first().ok_or(ObjectError::TypeError)?.get(),
            )?;
            ncl_object::with_root(ctx, &mut quoted_name, |ctx, quoted_name| {
                let property_symbol = symbol(ctx, runtime, property)?;
                let mut quoted_property = quote(ctx, runtime, property_symbol)?;
                ncl_object::with_root(ctx, &mut quoted_property, |ctx, quoted_property| {
                    // `(get name indicator)`'s indicator is evaluated: it
                    // must be the quoted property symbol (a bare one would
                    // compile as a read of the variable of that name, which
                    // is never bound).
                    let mut place = list(
                        ctx,
                        runtime,
                        &[get_symbol.get(), quoted_name.get(), quoted_property.get()],
                    )?;
                    ncl_object::with_root(ctx, &mut place, |ctx, place| {
                        let mut setf_symbol = symbol(ctx, runtime, "SETF")?;
                        ncl_object::with_root(ctx, &mut setf_symbol, |ctx, setf_symbol| {
                            let operation = list(
                                ctx,
                                runtime,
                                &[
                                    setf_symbol.get(),
                                    place.get(),
                                    roots.get(1).ok_or(ObjectError::TypeError)?.get(),
                                ],
                            )?;
                            progn_with_definition(
                                ctx,
                                runtime,
                                roots.first().ok_or(ObjectError::TypeError)?.get(),
                                operation,
                            )
                        })
                    })
                })
            })
        })
    })
}

fn defun(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    let parts = HeapRootedWords::new(ctx, &parts)?;
    let mut operator = symbol(ctx, runtime, "DEFUN")?;
    ncl_object::with_root(ctx, &mut operator, |ctx, operator| {
        if parts.first().ok_or(ObjectError::TypeError)?.get() != operator.get() {
            return Err(ObjectError::TypeError);
        }
        let [_, name, lambda_list, body @ ..] = parts.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        let block_name = if name.get().is_cons() {
            let names = form_elements(ctx, name.get())?;
            let names = HeapRootedWords::new(ctx, &names)?;
            let setf = symbol(ctx, runtime, "SETF")?;
            let [operator, base_name] = names.as_slice() else {
                return Err(ObjectError::TypeError);
            };
            if operator.get() != setf {
                return Err(ObjectError::TypeError);
            }
            ensure_symbol(ctx, base_name.get())?
        } else {
            ensure_symbol(ctx, name.get())?
        };
        let block_name = HeapRootedWord::new(ctx, block_name)?;
        ensure_list(ctx, lambda_list.get())?;
        function_definition(
            ctx,
            runtime,
            name,
            &block_name,
            "FDEFINITION",
            lambda_list,
            body,
        )
    })
}

fn defmacro(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    defmacro_like(runtime, ctx, args, values, "MACRO-FUNCTION")
}

fn variable_definition(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    always: bool,
    constant: bool,
    operator: &str,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    let minimum = if always { 2 } else { 1 };
    if !(minimum..=3).contains(&parts.len().saturating_sub(1)) {
        ctx.set_pending_lisp_error(LispError::ProgramError(
            ProgramError::WrongNumberOfArguments {
                minimum,
                maximum: Some(3),
            },
        ));
        return Err(ObjectError::TypeError);
    }
    ncl_object::with_roots(ctx, &parts, |ctx, parts| {
        let parts = parts.iter().map(|value| **value).collect::<Vec<_>>();
        ensure_form_operator(ctx, runtime, &parts, operator)?;
        let name = ensure_symbol(ctx, parts.get(1).copied().ok_or(ObjectError::TypeError)?)?;
        set_symbol_special(ctx, name, true)?;
        if constant {
            set_symbol_constant(ctx, name, true)?;
        }
        let value = parts.get(2).copied();
        let documentation = parts.get(3).copied();
        if value.is_none() && !always {
            return progn_with_definition(ctx, runtime, name, Word::NIL);
        }
        let value = value.unwrap_or(Word::NIL);
        let has_documentation = documentation.is_some();
        let documentation = documentation.unwrap_or(Word::NIL);
        ncl_object::with_roots(ctx, &[name, value, documentation], |ctx, roots| {
            let name = roots.first().ok_or(ObjectError::TypeError)?;
            let value = roots.get(1).ok_or(ObjectError::TypeError)?;
            let documentation = roots.get(2).ok_or(ObjectError::TypeError)?;
            let mut setq_symbol = symbol(ctx, runtime, "SETQ")?;
            ncl_object::with_root(ctx, &mut setq_symbol, |ctx, setq_symbol| {
                let mut setq = list(ctx, runtime, &[*setq_symbol, name.get(), value.get()])?;
                ncl_object::with_root(ctx, &mut setq, |ctx, setq| {
                    let operation = if always || constant {
                        *setq
                    } else {
                        let mut unless_symbol = symbol(ctx, runtime, "UNLESS")?;
                        ncl_object::with_root(ctx, &mut unless_symbol, |ctx, unless_symbol| {
                            let mut boundp_symbol = symbol(ctx, runtime, "BOUNDP")?;
                            ncl_object::with_root(ctx, &mut boundp_symbol, |ctx, boundp_symbol| {
                                let mut quoted_name = quote(ctx, runtime, name.get())?;
                                ncl_object::with_root(ctx, &mut quoted_name, |ctx, quoted_name| {
                                    let mut boundp =
                                        list(ctx, runtime, &[*boundp_symbol, *quoted_name])?;
                                    ncl_object::with_root(ctx, &mut boundp, |ctx, boundp| {
                                        list(ctx, runtime, &[*unless_symbol, *boundp, *setq])
                                    })
                                })
                            })
                        })?
                    };
                    let operation = if has_documentation {
                        documented(ctx, runtime, name.get(), operation, documentation.get())?
                    } else {
                        operation
                    };
                    progn_with_definition(ctx, runtime, name.get(), operation)
                })
            })
        })
    })
}

/// Build `(progn operation (ncl-ext::documentation-set 'name 'variable documentation))`.
///
/// The setter stays outside the `defvar` boundness guard: CLHS records the
/// docstring even when the variable already has a value.
fn documented(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    operation: Word,
    documentation: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, &[name, operation, documentation], |ctx, roots| {
        let [name, operation, documentation] = roots else {
            return Err(ObjectError::TypeError);
        };
        let mut quoted_name = quote(ctx, runtime, name.get())?;
        ncl_object::with_root(ctx, &mut quoted_name, |ctx, quoted_name| {
            let variable = symbol(ctx, runtime, "VARIABLE")?;
            let mut quoted_variable = quote(ctx, runtime, variable)?;
            ncl_object::with_root(ctx, &mut quoted_variable, |ctx, quoted_variable| {
                let mut setter = symbol(ctx, runtime, "NCL-EXT::DOCUMENTATION-SET")?;
                ncl_object::with_root(ctx, &mut setter, |ctx, setter| {
                    let mut set = list(
                        ctx,
                        runtime,
                        &[*setter, *quoted_name, *quoted_variable, documentation.get()],
                    )?;
                    ncl_object::with_root(ctx, &mut set, |ctx, set| {
                        let progn = symbol(ctx, runtime, "PROGN")?;
                        list(ctx, runtime, &[progn, operation.get(), *set])
                    })
                })
            })
        })
    })
}

fn defvar(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    variable_definition(runtime, ctx, args, false, false, "DEFVAR")
}

fn defparameter(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    variable_definition(runtime, ctx, args, true, false, "DEFPARAMETER")
}

fn defconstant(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    variable_definition(runtime, ctx, args, true, true, "DEFCONSTANT")
}

fn define_symbol_macro(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    ncl_object::with_roots(ctx, &parts, |ctx, roots| {
        let parts = roots.iter().map(|value| **value).collect::<Vec<_>>();
        ensure_form_operator(ctx, runtime, &parts, "DEFINE-SYMBOL-MACRO")?;
        let part = |index: usize| roots.get(index).ok_or(ObjectError::TypeError);
        if crate::environment::names_global_variable(ctx, part(1)?.get())? {
            return crate::environment::program_error_form(ctx, runtime);
        }
        let expansion = quote(ctx, runtime, part(2)?.get())?;
        property_definition(ctx, runtime, part(1)?.get(), "NCL::SYMBOL-MACRO", expansion)
    })
}

fn define_compiler_macro(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    defmacro_like(runtime, ctx, args, values, "COMPILER-MACRO-FUNCTION")
}

macro_rules! adapters {
    ($($adapter:ident => $callback:ident),+ $(,)?) => { $(
        pub fn $adapter(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &ncl_object::BuiltinArgs<'_>,
            values: &mut ncl_object::MultipleValues,
        ) -> Result<Word, ObjectError> {
            let words = (0..args.len()).filter_map(|index| args.get(index)).collect::<Vec<_>>();
            $callback(runtime, ctx, &words, values)
        }
    )+ }
}

adapters! {
    defun_adapter => defun,
    defmacro_adapter => defmacro,
    defvar_adapter => defvar,
    defparameter_adapter => defparameter,
    deftype_adapter => deftype,
    defconstant_adapter => defconstant,
    define_symbol_macro_adapter => define_symbol_macro,
    define_compiler_macro_adapter => define_compiler_macro,
    defsetf_adapter => defsetf,
    define_setf_expander_adapter => define_setf_expander,
}

#[cfg(test)]
#[path = "defining_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "defining_gc_tests.rs"]
mod defining_gc_tests;
