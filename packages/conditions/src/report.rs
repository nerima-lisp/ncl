//! Rendering a condition's report text (C5): `PRINC`/`FORMAT`'s `~A` of a
//! condition, and the default message an unhandled `ERROR`/`WARN`/`CERROR`
//! prints.

use std::cell::Cell;

use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, car, cdr, simple_vector_length,
    simple_vector_ref,
};

use crate::class::class_named;
use crate::condition_builtins::is_function;
use crate::register::{string_text, symbol_text};
use crate::slots::builtin_slot;

thread_local! {
    /// Whether [`unhandled_report`] is calling a report function.
    static REPORTING: Cell<bool> = const { Cell::new(false) };
}

/// Best-effort `PRINC`-style rendering of a single value for report text.
///
/// This is a small, self-contained fallback (fixnum, string, symbol), not a
/// general printer; unrecognized values fall back to `#<OBJECT>`. The real
/// printer's dispatch (`ncl-printer`) handles the general case.
fn describe_word(ctx: &ThreadContext, value: Word) -> String {
    if let Some(number) = value.as_fixnum() {
        return number.to_string();
    }
    if let Some(text) = string_text(ctx, value) {
        return text;
    }
    if let Ok(text) = symbol_text(ctx, value) {
        return text;
    }
    "#<OBJECT>".to_owned()
}

fn describe_function_name(ctx: &ThreadContext, value: Word) -> String {
    if !value.is_cons() {
        return describe_word(ctx, value);
    }
    let setf_name = (|| -> Option<Word> {
        let operator = car(ctx, value).ok()?;
        if symbol_text(ctx, operator).ok()? != "SETF" {
            return None;
        }
        let arguments = cdr(ctx, value).ok()?;
        if !arguments.is_cons() {
            return None;
        }
        let name = car(ctx, arguments).ok()?;
        symbol_text(ctx, name).ok()?;
        if !matches!(cdr(ctx, arguments), Ok(tail) if tail == Word::NIL) {
            return None;
        }
        Some(name)
    })();
    setf_name.map_or_else(
        || "#<OBJECT>".to_owned(),
        |name| format!("(SETF {})", describe_word(ctx, name)),
    )
}

/// Expand a `SIMPLE-CONDITION`-shaped `(format-control . format-arguments)`
/// report, honoring the `~a`/`~A` directive.
fn format_simple_report(ctx: &ThreadContext, control: &str, mut arguments: Word) -> String {
    let mut report = String::new();
    let mut chars = control.chars();
    while let Some(character) = chars.next() {
        if character == '~' {
            if let Some(directive) = chars.next() {
                if matches!(directive, 'a' | 'A') {
                    if let Ok(argument) = car(ctx, arguments) {
                        arguments = cdr(ctx, arguments).unwrap_or(Word::NIL);
                        report.push_str(&describe_word(ctx, argument));
                    } else {
                        report.push('~');
                        report.push(directive);
                    }
                } else {
                    report.push('~');
                    report.push(directive);
                }
            } else {
                report.push('~');
            }
        } else {
            report.push(character);
        }
    }
    report
}

/// The `:REPORT` that `DEFINE-CONDITION` gave the class of a condition.
fn class_report(ctx: &ThreadContext, class: Word) -> Option<Word> {
    if simple_vector_length(ctx, class).unwrap_or(0) <= crate::slots::REPORT_SLOT {
        return None;
    }
    simple_vector_ref(ctx, class, crate::slots::REPORT_SLOT).ok()
}

/// A function that writes the report of a condition, with what it is called on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportFunction {
    /// The `:REPORT` function of the class, called with the condition and a
    /// stream.
    Class(Word),
    /// The format control of a `SIMPLE-CONDITION`, called with a stream and the
    /// elements of the list `arguments`.
    FormatControl {
        /// The function, such as one that `FORMATTER` makes.
        control: Word,
        /// The format arguments, which need not be a proper list.
        arguments: Word,
    },
}

/// The function that reports a condition, or `None` when the condition is not
/// reported by a function. A `:REPORT` of its class hides a format control.
#[must_use]
pub fn report_function(ctx: &ThreadContext, condition: Word) -> Option<ReportFunction> {
    let class = crate::condition_class_of(ctx, condition).ok()?.as_word();
    if let Some(report) = class_report(ctx, class) {
        if is_function(ctx, report) {
            return Some(ReportFunction::Class(report));
        }
        if string_text(ctx, report).is_some() {
            return None;
        }
    }
    let control = builtin_slot(ctx, condition, "FORMAT-CONTROL").ok()?;
    let arguments = builtin_slot(ctx, condition, "FORMAT-ARGUMENTS").ok()?;
    is_function(ctx, control).then_some(ReportFunction::FormatControl { control, arguments })
}

/// The report of a condition no handler took: the text that its report function
/// writes when it has one, and otherwise [`condition_report`].
///
/// A condition that a report function itself leaves unhandled is reported
/// without calling report functions, so a function that signals its own
/// condition does not recur.
///
/// # Errors
/// Returns the failure of the report function, or the exit it took, after
/// writing [`condition_report`] to the process error stream.
pub fn unhandled_report(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    condition: &HeapRootedWord,
) -> Result<Option<String>, ObjectError> {
    let default = condition_report(ctx, condition.get());
    if REPORTING.get() || report_function(ctx, condition.get()).is_none() {
        return Ok(default);
    }
    let Some(printer) = runtime.function(ctx, "COMMON-LISP", "PRINC-TO-STRING") else {
        return Ok(default);
    };
    REPORTING.set(true);
    let text = ctx.invoke_condition_handler(printer, &[condition.get()]);
    REPORTING.set(false);
    match text {
        Ok(text) => Ok(string_text(ctx, text).or(default)),
        Err(error) => {
            eprintln!("{}", default.unwrap_or_default());
            Err(error)
        }
    }
}

/// Render a condition's report text.
///
/// Dispatches on its most specific known class: a `DEFINE-CONDITION`-supplied
/// `:report` string, a `SIMPLE-CONDITION`'s format-control/arguments, a
/// `TYPE-ERROR`'s datum/expected-type, or a generic `<class-name> condition`
/// fallback.
///
/// # Errors
/// This never fails outright; `None` means no report could be produced at
/// all (a malformed instance).
#[must_use]
pub fn condition_report(ctx: &ThreadContext, condition: Word) -> Option<String> {
    let class = crate::condition_class_of(ctx, condition).ok()?.as_word();
    if let Some(text) = class_report(ctx, class).and_then(|report| string_text(ctx, report)) {
        return Some(text);
    }
    if class_named(ctx, class, "SIMPLE-CONDITION").unwrap_or(false) {
        let control = string_text(ctx, builtin_slot(ctx, condition, "FORMAT-CONTROL").ok()?)?;
        let arguments = builtin_slot(ctx, condition, "FORMAT-ARGUMENTS").unwrap_or(Word::NIL);
        return Some(format_simple_report(ctx, &control, arguments));
    }
    if class_named(ctx, class, "UNDEFINED-FUNCTION").unwrap_or(false) {
        let name = builtin_slot(ctx, condition, "NAME").ok()?;
        return Some(format!(
            "The function {} is undefined.",
            describe_function_name(ctx, name)
        ));
    }
    if class_named(ctx, class, "TYPE-ERROR").unwrap_or(false) {
        let datum = builtin_slot(ctx, condition, "DATUM").ok()?;
        let expected = builtin_slot(ctx, condition, "EXPECTED-TYPE").ok()?;
        return Some(format!(
            "The value {} is not of type {}.",
            describe_word(ctx, datum),
            describe_word(ctx, expected)
        ));
    }
    let name = crate::condition_class_name(ctx, crate::ConditionClass::from_word(class)).ok()?;
    Some(format!("{} condition", string_text(ctx, name)?))
}
