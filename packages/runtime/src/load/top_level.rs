use crate::evalwhen::{OrdinaryForm, TopLevelMode, eval_when_mode};
use crate::{Evaluation, RuntimeError};
use ncl_compiler_front::form::word_string;
use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectRef, Runtime as ObjectRuntime, Word, classify_object,
    make_cons, symbol_name, symbol_package,
};
use ncl_reader::{ReadOptions, Readtable};
use ncl_readtables::Readtable as ObjectReadtable;

/// The definitions that later forms of the same file need while they are
/// compiled, so `compile-file` evaluates them (CLHS 3.2.3.1.1).
const COMPILE_TIME_DEFINITIONS: [&str; 11] = [
    "DEFMACRO",
    "DEFINE-COMPILER-MACRO",
    "DEFINE-SYMBOL-MACRO",
    "DEFTYPE",
    "DEFSETF",
    "DEFINE-SETF-EXPANDER",
    "DEFSTRUCT",
    "DEFINE-CONDITION",
    "DEFCONSTANT",
    "DEFPACKAGE",
    "IN-PACKAGE",
];

/// The other definitions, which [`TopLevelMode::LoadDefinitions`] evaluates too.
const OTHER_DEFINITIONS: [&str; 8] = [
    "DECLAIM",
    "DEFCLASS",
    "DEFGENERIC",
    "DEFINE-METHOD-COMBINATION",
    "DEFMETHOD",
    "DEFPARAMETER",
    "DEFUN",
    "DEFVAR",
];

/// Whether `mode`, which does not evaluate ordinary forms, evaluates a call of
/// the `COMMON-LISP` macro `name`.
fn evaluates_definition(mode: TopLevelMode, name: &str) -> bool {
    match mode.ordinary_form() {
        OrdinaryForm::Evaluate | OrdinaryForm::EvaluateFasl => false,
        OrdinaryForm::Compile => COMPILE_TIME_DEFINITIONS.contains(&name),
        OrdinaryForm::Skip => {
            COMPILE_TIME_DEFINITIONS.contains(&name) || OTHER_DEFINITIONS.contains(&name)
        }
    }
}

pub(super) fn eval_top_level(
    runtime: &mut Evaluation<'_>,
    options: &mut ReadOptions,
    form: Word,
    mode: TopLevelMode,
) -> Result<Word, RuntimeError> {
    let form = HeapRootedWord::new(&runtime.context, form)?;
    process(runtime, options, &form, &mut Vec::new(), mode)
}

/// Process `form`, which stands inside the `enclosing` operators.
///
/// Each of `enclosing` is the start of a `locally`, `macrolet`, or
/// `symbol-macrolet` form up to its body, outermost first.
fn process(
    runtime: &mut Evaluation<'_>,
    options: &mut ReadOptions,
    form: &HeapRootedWord,
    enclosing: &mut Vec<HeapRootedWords>,
    mode: TopLevelMode,
) -> Result<Word, RuntimeError> {
    // Evaluation expands the local macros itself, and nothing else here
    // depends on the forms inside.
    if mode == TopLevelMode::Execute && !enclosing.is_empty() {
        return process_ordinary(runtime, options, form, enclosing, OrdinaryForm::Evaluate);
    }
    let ordinary = mode.ordinary_form();
    // A `progn` or `eval-when` that a macro call yields is processed one form
    // at a time, like a written one.
    keeping_readtable(runtime, options, |runtime| {
        runtime.expand_top_level_macros(form, enclosing, |name| {
            name.package_name() == Some("COMMON-LISP") && evaluates_definition(mode, &name.name)
        })
    })?;
    if !matches!(
        classify_object(&runtime.context, form.get()),
        ObjectRef::Cons(_)
    ) {
        return process_ordinary(runtime, options, form, enclosing, ordinary);
    }
    let elements = ncl_compiler_front::form::list(&mut runtime.context, form.get())?;
    let Some((head, arguments)) = elements.split_first() else {
        return process_ordinary(runtime, options, form, enclosing, ordinary);
    };
    let Some(name) = top_level_name(&runtime.context, &runtime.access.object, *head)? else {
        return process_ordinary(runtime, options, form, enclosing, ordinary);
    };
    let (body_start, body_mode, encloses) = if name == "PROGN" {
        (0, mode, false)
    } else if name == "EVAL-WHEN" {
        let Some(body_mode) = eval_when_mode(runtime, arguments, mode)? else {
            return Ok(Word::NIL);
        };
        (1, body_mode, false)
    } else if name == "LOCALLY" {
        let declarations =
            leading_declarations(&mut runtime.context, &runtime.access.object, arguments);
        (declarations, mode, true)
    } else if name == "MACROLET" || name == "SYMBOL-MACROLET" {
        let after_definitions = arguments.get(1..).unwrap_or_default();
        let declarations = leading_declarations(
            &mut runtime.context,
            &runtime.access.object,
            after_definitions,
        );
        (1 + declarations, mode, true)
    } else {
        let treatment = if evaluates_definition(mode, &name) {
            OrdinaryForm::Evaluate
        } else {
            ordinary
        };
        return process_ordinary(runtime, options, form, enclosing, treatment);
    };
    let (Some(start), Some(body)) = (elements.get(..=body_start), arguments.get(body_start..))
    else {
        return process_ordinary(runtime, options, form, enclosing, ordinary);
    };
    if body.is_empty() {
        return process_ordinary(runtime, options, form, enclosing, body_mode.ordinary_form());
    }
    let body = HeapRootedWords::new(&runtime.context, body)?;
    let outer = enclosing.len();
    if encloses {
        enclosing.push(HeapRootedWords::new(&runtime.context, start)?);
    }
    let result = HeapRootedWord::new(&runtime.context, Word::NIL)?;
    let processed: Result<(), RuntimeError> = body.iter().try_for_each(|form| {
        result.set(process(runtime, options, form, enclosing, body_mode)?);
        Ok(())
    });
    enclosing.truncate(outer);
    processed.map(|()| result.get())
}

/// Treat a form that has no top-level forms inside as `treatment` says.
///
/// The form is held by a heap root across the call, which needs the whole
/// `Runtime` and therefore excludes a [`ncl_object::Scope`] borrowed from its
/// context.
fn process_ordinary(
    runtime: &mut Evaluation<'_>,
    options: &mut ReadOptions,
    form: &HeapRootedWord,
    enclosing: &[HeapRootedWords],
    treatment: OrdinaryForm,
) -> Result<Word, RuntimeError> {
    let whole = HeapRootedWord::new(&runtime.context, form.get())?;
    for start in enclosing.iter().rev() {
        whole.set(make_cons(
            &mut runtime.context,
            &runtime.access.object,
            whole.get(),
            Word::NIL,
        )?);
        for word in start.as_slice().iter().rev() {
            whole.set(make_cons(
                &mut runtime.context,
                &runtime.access.object,
                word.get(),
                whole.get(),
            )?);
        }
    }
    keeping_readtable(runtime, options, |runtime| match treatment {
        OrdinaryForm::Evaluate => runtime.load_form(whole.get()),
        OrdinaryForm::EvaluateFasl => runtime.load_fasl_form(whole.get()),
        OrdinaryForm::Compile => runtime.compile_only(whole.get()).map(|()| Word::NIL),
        OrdinaryForm::Skip => Ok(Word::NIL),
    })
}

fn top_level_name(
    ctx: &ncl_object::ThreadContext,
    runtime: &ObjectRuntime,
    word: Word,
) -> Result<Option<String>, RuntimeError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    let Some(common_lisp) = runtime.find_package(ctx, "COMMON-LISP") else {
        return Ok(None);
    };
    if symbol_package(ctx, word)? != common_lisp {
        return Ok(None);
    }
    Ok(Some(word_string(ctx, symbol_name(ctx, word)?)?))
}

fn leading_declarations(
    ctx: &mut ncl_object::ThreadContext,
    runtime: &ObjectRuntime,
    forms: &[Word],
) -> usize {
    forms
        .iter()
        .take_while(|form| {
            let Ok(elements) = ncl_compiler_front::form::list(ctx, **form) else {
                return false;
            };
            elements
                .first()
                .and_then(|head| top_level_name(ctx, runtime, *head).ok().flatten())
                .is_some_and(|name| name == "DECLARE")
        })
        .count()
}

/// Run `evaluate` with the reader's readtable rooted, and refresh the cached
/// word afterwards: evaluation can collect and move it.
fn keeping_readtable<T>(
    runtime: &mut Evaluation<'_>,
    options: &mut ReadOptions,
    evaluate: impl FnOnce(&mut Evaluation<'_>) -> Result<T, RuntimeError>,
) -> Result<T, RuntimeError> {
    let readtable_root =
        HeapRootedWord::new(&runtime.context, options.readtable().object().as_word())?;
    let evaluated = evaluate(runtime);
    let readtable = readtable_root.get();
    readtable_root
        .release()
        .map_err(|_| RuntimeError::Native("load: form root stack corrupted".to_owned()))?;
    options.set_readtable(Readtable::from_object(ObjectReadtable::from_word(
        readtable,
    )));
    evaluated
}
