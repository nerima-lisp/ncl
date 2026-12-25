//! Rendering a condition's report text (C5): `PRINC`/`FORMAT`'s `~A` of a
//! condition, and the default message an unhandled `ERROR`/`WARN`/`CERROR`
//! prints.

use ncl_object::{
    FunctionObject, ThreadContext, Word, car, cdr, simple_vector_length, simple_vector_ref,
};

use crate::class::class_named;
use crate::register::{string_text, symbol_text};
use crate::slots::builtin_slot;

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

/// The `:REPORT` function of a condition, called with the condition and a
/// stream, or `None` when its class has no such function.
#[must_use]
pub fn report_function(ctx: &ThreadContext, condition: Word) -> Option<Word> {
    let class = crate::condition_class_of(ctx, condition).ok()?.as_word();
    FunctionObject::try_from(class_report(ctx, class)?)
        .ok()
        .map(FunctionObject::as_word)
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
