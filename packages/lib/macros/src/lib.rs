//! Builtin registration and small, structural macro expanders.
#![expect(
    clippy::missing_errors_doc,
    reason = "macro expansion helpers return shared ObjectError values that the evaluator maps to Lisp conditions"
)]

mod backquote;
mod constantp;
mod control;
mod declaim;
mod defining;
mod definition_support;
pub(crate) mod destructuring;
mod environment;
mod file_stream;
mod form;
mod formatter;
mod function_call;
mod functions;
mod iteration;
mod r#loop;
mod macroexpand;
mod owned_macros;
mod packaging;
mod place;
mod pretty;
mod psetq;
mod setf;
mod setf_places;
mod setf_support;
mod standard_io_syntax;
mod string_stream;
mod system_macros;

use owned_macros::{MACROS, OWNED_MACROS};

pub use defining::local_macro_lambda;
pub use form::{elements, fresh_symbol, list, symbol};
pub use place::{PlaceExpander, PlaceRegistry, SetfExpansion, register_place};
pub use setf::{
    expand_decf, expand_get_setf_expansion, expand_incf, expand_pop, expand_psetf, expand_push,
    expand_remf, expand_rotatef, expand_setf, expand_shiftf,
};

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, ObjectError, Package, Parameter, ParameterType,
    Runtime, ThreadContext, Word, set_symbol_macro, set_symbol_special,
};

const CL: &str = "COMMON-LISP";
const FORM: Parameter = Parameter {
    name: BuiltinName::new("FORM"),
    ty: ParameterType::Any,
};
const ENVIRONMENT: Parameter = Parameter {
    name: BuiltinName::new("ENVIRONMENT"),
    ty: ParameterType::Any,
};
const MACRO_LAMBDA_LIST: LambdaList = LambdaList::fixed(&[FORM, ENVIRONMENT]);
const PLACE: Parameter = Parameter {
    name: BuiltinName::new("PLACE"),
    ty: ParameterType::Any,
};
fn expansion_arg(args: &[Word]) -> Result<Word, ObjectError> {
    args.first().copied().ok_or(ObjectError::TypeError)
}

/// The environment object a builtin macro was called with, `NIL` when absent.
fn environment_arg(ctx: &ThreadContext, args: &[Word]) -> Result<HeapRootedWord, ObjectError> {
    HeapRootedWord::new(ctx, args.get(1).copied().unwrap_or(Word::NIL))
}

type LegacyBuiltin = fn(
    &Runtime,
    &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError>;

fn call_legacy(
    callback: LegacyBuiltin,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let words = (0..args.len())
        .filter_map(|index| args.get(index))
        .collect::<Vec<_>>();
    callback(runtime, ctx, &words, values)
}

macro_rules! adapters {
    ($($adapter:ident => $callback:path),+ $(,)?) => {
        $(fn $adapter(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut ncl_object::MultipleValues,
        ) -> Result<Word, ObjectError> {
            call_legacy($callback, ctx, runtime, args, values)
        })+
    };
}

fn macro_arguments(ctx: &mut ThreadContext, form: Word) -> Result<Vec<Word>, ObjectError> {
    let mut parts = elements(ctx, form)?;
    if parts.is_empty() {
        return Err(ObjectError::TypeError);
    }
    parts.remove(0);
    Ok(parts)
}

fn setf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_setf)
}

fn psetf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_psetf)
}

fn call_macro(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
    expand: impl FnOnce(
        &mut ThreadContext,
        &Runtime,
        &PlaceRegistry,
        &[Word],
    ) -> Result<Word, ObjectError>,
) -> Result<Word, ObjectError> {
    let form = expansion_arg(args)?;
    let environment = environment_arg(ctx, args)?;
    let arguments = macro_arguments(ctx, form)?;
    let places = PlaceRegistry::new(runtime).with_environment(&environment);
    expand(ctx, runtime, &places, &arguments)
}

fn incf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_incf)
}
fn decf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_decf)
}
fn push_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, |ctx, runtime, places, args| {
        expand_push(ctx, runtime, places, args, false)
    })
}
fn pushnew_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, |ctx, runtime, places, args| {
        expand_push(ctx, runtime, places, args, true)
    })
}
fn pop_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_pop)
}
fn remf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_remf)
}
fn shiftf_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_shiftf)
}
fn rotatef_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, expand_rotatef)
}

fn get_setf_expansion_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let place_word = expansion_arg(args)?;
    let environment = environment_arg(ctx, args)?;
    let [temporary, value_forms, store, store_form, access_form] =
        setf_support::get_setf_expansion_values(ctx, runtime, place_word, &environment)?;
    values.set(&[temporary, value_forms, store, store_form, access_form]);
    Ok(temporary)
}
fn get_setf_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let words = (0..args.len())
        .filter_map(|index| args.get(index))
        .collect::<Vec<_>>();
    get_setf_expansion_callback(runtime, ctx, &words, values)
}

adapters!
    (setf_adapter => setf_callback,
     psetf_adapter => psetf_callback,
     incf_adapter => incf_callback,
     decf_adapter => decf_callback,
     push_adapter => push_callback,
     pushnew_adapter => pushnew_callback,
     pop_adapter => pop_callback,
     remf_adapter => remf_callback,
     shiftf_adapter => shiftf_callback,
     rotatef_adapter => rotatef_callback);

fn with_standard_io_syntax_callback(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_macro(runtime, ctx, args, values, |ctx, runtime, places, args| {
        standard_io_syntax::expand(ctx, runtime, *places, args)
    })
}

fn with_standard_io_syntax_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    call_legacy(with_standard_io_syntax_callback, ctx, runtime, args, values)
}

fn callback_for(name: &str) -> Option<ncl_object::RustBuiltin> {
    match name {
        "SETF" => Some(setf_adapter),
        "PSETF" => Some(psetf_adapter),
        "INCF" => Some(incf_adapter),
        "DECF" => Some(decf_adapter),
        "DECLAIM" => Some(declaim::declaim_adapter),
        "PUSH" => Some(push_adapter),
        "PUSHNEW" => Some(pushnew_adapter),
        "POP" => Some(pop_adapter),
        "REMF" => Some(remf_adapter),
        "SHIFTF" => Some(shiftf_adapter),
        "ROTATEF" => Some(rotatef_adapter),
        "DEFUN" => Some(defining::defun_adapter),
        "DEFMACRO" => Some(defining::defmacro_adapter),
        "DEFVAR" => Some(defining::defvar_adapter),
        "DEFPARAMETER" => Some(defining::defparameter_adapter),
        "DEFTYPE" => Some(defining::deftype_adapter),
        "DEFCONSTANT" => Some(defining::defconstant_adapter),
        "DEFINE-SYMBOL-MACRO" => Some(defining::define_symbol_macro_adapter),
        "DEFINE-COMPILER-MACRO" => Some(defining::define_compiler_macro_adapter),
        "DEFSETF" => Some(defining::defsetf_adapter),
        "DEFINE-SETF-EXPANDER" => Some(defining::define_setf_expander_adapter),
        "DEFPACKAGE" => Some(packaging::defpackage_adapter),
        "IN-PACKAGE" => Some(packaging::in_package_adapter),
        "WHEN" => Some(control::expand_when_adapter),
        "UNLESS" => Some(control::expand_unless_adapter),
        "AND" => Some(control::expand_and_adapter),
        "OR" => Some(control::expand_or_adapter),
        "COND" => Some(control::expand_cond_adapter),
        "CASE" => Some(control::expand_case_adapter),
        "ECASE" => Some(control::expand_ecase_adapter),
        "CCASE" => Some(control::expand_ccase_adapter),
        "TYPECASE" => Some(control::expand_typecase_adapter),
        "ETYPECASE" => Some(control::expand_etypecase_adapter),
        "CTYPECASE" => Some(control::expand_ctypecase_adapter),
        "PROG" => Some(control::expand_prog_adapter),
        "PROG*" => Some(control::expand_prog_star_adapter),
        "PROG1" => Some(control::expand_prog1_adapter),
        "PROG2" => Some(control::expand_prog2_adapter),
        "RETURN" => Some(control::expand_return_adapter),
        "NTH-VALUE" => Some(control::expand_nth_value_adapter),
        "MULTIPLE-VALUE-LIST" => Some(control::expand_multiple_value_list_adapter),
        "MULTIPLE-VALUE-BIND" => Some(control::expand_multiple_value_bind_adapter),
        "MULTIPLE-VALUE-SETQ" => Some(psetq::expand_multiple_value_setq),
        "DO" => Some(control::expand_do_adapter),
        "DO*" => Some(control::expand_do_star_adapter),
        "PSETQ" => Some(psetq::expand),
        "HANDLER-BIND" => Some(control::expand_handler_bind_adapter),
        "HANDLER-CASE" => Some(control::expand_handler_case_adapter),
        "IGNORE-ERRORS" => Some(control::expand_ignore_errors_adapter),
        "RESTART-BIND" => Some(control::expand_restart_bind_adapter),
        "RESTART-CASE" => Some(control::expand_restart_case_adapter),
        "WITH-SIMPLE-RESTART" => Some(control::expand_with_simple_restart_adapter),
        "CHECK-TYPE" => Some(control::expand_check_type_adapter),
        "ASSERT" => Some(control::expand_assert_adapter),
        "DEFINE-CONDITION" => Some(control::expand_define_condition_adapter),
        "WITH-INPUT-FROM-STRING" => Some(string_stream::expand_input_adapter),
        "WITH-OPEN-FILE" => Some(file_stream::expand_with_open_file_adapter),
        "WITH-OPEN-STREAM" => Some(file_stream::expand_with_open_stream_adapter),
        "WITH-OUTPUT-TO-STRING" => Some(string_stream::expand_output_adapter),
        "WITH-STANDARD-IO-SYNTAX" => Some(with_standard_io_syntax_adapter),
        "DESTRUCTURING-BIND" => Some(iteration::expand_destructuring_bind_adapter),
        "DO-ALL-SYMBOLS" => Some(iteration::expand_do_all_symbols_adapter),
        "DO-EXTERNAL-SYMBOLS" => Some(iteration::expand_do_external_symbols_adapter),
        "DO-SYMBOLS" => Some(iteration::expand_do_symbols_adapter),
        "WITH-HASH-TABLE-ITERATOR" => Some(iteration::expand_with_hash_table_iterator_adapter),
        "WITH-PACKAGE-ITERATOR" => Some(iteration::expand_with_package_iterator_adapter),
        "DOLIST" => Some(iteration::expand_dolist_adapter),
        "DOTIMES" => Some(iteration::expand_dotimes_adapter),
        "FORMATTER" => Some(formatter::expand_formatter_adapter),
        "LOOP" => Some(r#loop::expand_loop_callback),
        "PPRINT-EXIT-IF-LIST-EXHAUSTED" => Some(pretty::expand_exit_adapter),
        "PPRINT-LOGICAL-BLOCK" => Some(pretty::expand_logical_block_adapter),
        "PPRINT-POP" => Some(pretty::expand_pop_adapter),
        "QUASIQUOTE" => Some(backquote::expand_quasiquote_adapter),
        "LAMBDA" => Some(system_macros::expand_lambda),
        "STEP" => Some(system_macros::expand_step),
        "TIME" => Some(system_macros::expand_time),
        "TRACE" => Some(system_macros::expand_trace),
        "UNTRACE" => Some(system_macros::expand_untrace),
        "WITH-COMPILATION-UNIT" => Some(system_macros::expand_with_compilation_unit),
        "WITH-CONDITION-RESTARTS" => Some(system_macros::expand_with_condition_restarts),
        _ => None,
    }
}

/// Register the symbols owned by this crate.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    definition_support::register_runtime_support(&mut ctx, runtime)?;
    setf_places::register(&mut ctx, runtime)?;
    system_macros::register(&mut ctx, runtime)?;
    for &name in OWNED_MACROS {
        let symbol = Package::from_word(runtime.ensure_package(&mut ctx, CL)?)
            .intern(&mut ctx, runtime, name)?
            .0;
        set_symbol_macro(&mut ctx, symbol, true)?;
    }
    for &name in MACROS {
        let Some(callback) = callback_for(name) else {
            continue;
        };
        let implementation = BuiltinImplementation::adapted(
            Builtin {
                lambda_list: MACRO_LAMBDA_LIST,
                convention: BuiltinConvention::Adapted,
            },
            callback,
            |args| {
                Ok((0..args.len())
                    .filter_map(|index| args.get(index))
                    .collect())
            },
        );
        let function = runtime.register_builtin(
            &mut ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation,
        )?;
        let _ = function;
    }
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("GET-SETF-EXPANSION"),
        ),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(&[PLACE], &[ENVIRONMENT]),
                convention: BuiltinConvention::Adapted,
            },
            get_setf_adapter,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    functions::register(runtime, &mut ctx)?;
    function_call::register(&mut ctx, runtime)?;
    macroexpand::register(&mut ctx, runtime)?;
    let variable = Package::from_word(runtime.ensure_package(&mut ctx, CL)?)
        .intern(&mut ctx, runtime, "*MACROEXPAND-HOOK*")?
        .0;
    set_symbol_special(&mut ctx, variable, true)?;
    ncl_object::set_symbol_value(&mut ctx, variable, Word::NIL)?;
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "registration tests assert on valid macro setup and expected expansion failures"
)]
#[path = "tests/registration.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/formatter_tests.rs"]
mod formatter_tests;

#[cfg(test)]
#[path = "tests/coverage.rs"]
mod coverage_tests;

#[cfg(test)]
#[path = "tests/file_stream_tests.rs"]
mod file_stream_tests;
