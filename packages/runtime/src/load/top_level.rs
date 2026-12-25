use crate::evalwhen::{TopLevelMode, eval_when_mode};
use crate::{Runtime, RuntimeError};
use ncl_compiler_front::SymbolRef;
use ncl_compiler_front::form::word_string;
use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectRef, Runtime as ObjectRuntime, Word, classify_object,
    make_cons, symbol_name, symbol_package,
};
use ncl_reader::{ReadOptions, Readtable};
use ncl_readtables::Readtable as ObjectReadtable;

/// The definitions that later forms of the same file need while they are
/// compiled, so `compile-file` evaluates them (CLHS 3.2.3.1.1).
const COMPILE_TIME_DEFINITIONS: [&str; 10] = [
    "DEFMACRO",
    "DEFINE-COMPILER-MACRO",
    "DEFINE-SYMBOL-MACRO",
    "DEFTYPE",
    "DEFSETF",
    "DEFINE-SETF-EXPANDER",
    "DEFSTRUCT",
    "DEFINE-CONDITION",
    "DEFPACKAGE",
    "IN-PACKAGE",
];

/// Whether `operator` names a definition that `compile-file` also evaluates.
pub fn is_compile_time_definition(operator: &SymbolRef) -> bool {
    operator.package_name() == Some("COMMON-LISP")
        && COMPILE_TIME_DEFINITIONS.contains(&operator.name.as_str())
}

pub(super) fn eval_top_level(
    runtime: &mut Runtime,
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
    runtime: &mut Runtime,
    options: &mut ReadOptions,
    form: &HeapRootedWord,
    enclosing: &mut Vec<HeapRootedWords>,
    mode: TopLevelMode,
) -> Result<Word, RuntimeError> {
    // Evaluation expands the local macros itself, and nothing else here
    // depends on the forms inside.
    if mode == TopLevelMode::Execute && !enclosing.is_empty() {
        return process_ordinary(runtime, options, form, enclosing, true);
    }
    let evaluates = !mode.compiles_only();
    // A `progn` or `eval-when` that a macro call yields is processed one form
    // at a time, like a written one.
    keeping_readtable(runtime, options, |runtime| {
        runtime.expand_top_level_macros(form, enclosing, !evaluates)
    })?;
    if !matches!(
        classify_object(&runtime.context, form.get()),
        ObjectRef::Cons(_)
    ) {
        return process_ordinary(runtime, options, form, enclosing, evaluates);
    }
    let elements = ncl_compiler_front::form::list(&mut runtime.context, form.get())?;
    let Some((head, arguments)) = elements.split_first() else {
        return process_ordinary(runtime, options, form, enclosing, evaluates);
    };
    let Some(name) = top_level_name(&runtime.context, &runtime.object, *head)? else {
        return process_ordinary(runtime, options, form, enclosing, evaluates);
    };
    let (body_start, body_mode, encloses) = if name == "PROGN" {
        (0, mode, false)
    } else if name == "EVAL-WHEN" {
        let Some(body_mode) = eval_when_mode(runtime, arguments, mode)? else {
            return Ok(Word::NIL);
        };
        (1, body_mode, false)
    } else if name == "LOCALLY" {
        let declarations = leading_declarations(&mut runtime.context, &runtime.object, arguments);
        (declarations, mode, true)
    } else if name == "MACROLET" || name == "SYMBOL-MACROLET" {
        let after_definitions = arguments.get(1..).unwrap_or_default();
        let declarations =
            leading_declarations(&mut runtime.context, &runtime.object, after_definitions);
        (1 + declarations, mode, true)
    } else {
        let evaluates = evaluates || COMPILE_TIME_DEFINITIONS.contains(&name.as_str());
        return process_ordinary(runtime, options, form, enclosing, evaluates);
    };
    let (Some(start), Some(body)) = (elements.get(..=body_start), arguments.get(body_start..))
    else {
        return process_ordinary(runtime, options, form, enclosing, evaluates);
    };
    if body.is_empty() {
        return process_ordinary(
            runtime,
            options,
            form,
            enclosing,
            !body_mode.compiles_only(),
        );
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

/// Compile a form that has no top-level forms inside, and run it when
/// `evaluates` is set.
///
/// The form is held by a heap root across the call, which needs the whole
/// `Runtime` and therefore excludes a [`ncl_object::Scope`] borrowed from its
/// context.
fn process_ordinary(
    runtime: &mut Runtime,
    options: &mut ReadOptions,
    form: &HeapRootedWord,
    enclosing: &[HeapRootedWords],
    evaluates: bool,
) -> Result<Word, RuntimeError> {
    let whole = HeapRootedWord::new(&runtime.context, form.get())?;
    for start in enclosing.iter().rev() {
        whole.set(make_cons(
            &mut runtime.context,
            &runtime.object,
            whole.get(),
            Word::NIL,
        )?);
        for word in start.as_slice().iter().rev() {
            whole.set(make_cons(
                &mut runtime.context,
                &runtime.object,
                word.get(),
                whole.get(),
            )?);
        }
    }
    keeping_readtable(runtime, options, |runtime| {
        if evaluates {
            runtime.load_form(whole.get())
        } else {
            runtime.compile_only(whole.get()).map(|()| Word::NIL)
        }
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
    runtime: &mut Runtime,
    options: &mut ReadOptions,
    evaluate: impl FnOnce(&mut Runtime) -> Result<T, RuntimeError>,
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
