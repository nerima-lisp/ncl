//! Keyword argument parsing shared by every sequence builtin (CLHS 3.4.1.4).

use ncl_object::{
    LispError, ObjectError, ObjectRef, ProgramError, Runtime, ThreadContext, Word, classify_object,
    string_length, string_ref, symbol_name, symbol_package,
};

/// The accepted keywords a call supplied, each with its leftmost value.
pub struct Keywords(Vec<(&'static str, Word)>);

impl Keywords {
    pub fn get(&self, name: &str) -> Option<Word> {
        self.0
            .iter()
            .find(|(supplied, _)| *supplied == name)
            .map(|(_, value)| *value)
    }
}

const fn reject(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}

/// The name of `word` when it is a symbol of the KEYWORD package.
fn keyword_name(
    ctx: &ThreadContext,
    keyword_package: Option<Word>,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(None);
    };
    if keyword_package != Some(symbol_package(ctx, symbol)?) {
        return Ok(None);
    }
    let name = symbol_name(ctx, symbol)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}

/// Parse `pairs` against the `accepted` keyword names.
///
/// An odd number of arguments, a key that is not a symbol, or a key outside
/// `accepted` without a true leftmost `:ALLOW-OTHER-KEYS`, signals a
/// `program-error`.
pub fn parse_keywords(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    pairs: &[Word],
    accepted: &[&'static str],
) -> Result<Keywords, ObjectError> {
    let (pairs, []) = pairs.as_chunks::<2>() else {
        return Err(reject(ctx, ProgramError::OddKeywordArguments));
    };
    if pairs.is_empty() {
        return Ok(Keywords(Vec::new()));
    }
    let keyword_package = runtime.find_package(ctx, "KEYWORD");
    let mut supplied = Keywords(Vec::new());
    let mut allow_other_keys = None;
    let mut unknown = false;
    for &[key, value] in pairs {
        if !matches!(classify_object(ctx, key), ObjectRef::Symbol(_)) {
            return Err(reject(ctx, ProgramError::UnknownKeyword));
        }
        let name = keyword_name(ctx, keyword_package, key)?;
        if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
        } else if let Some(&accepted) = accepted
            .iter()
            .find(|accepted| name.as_deref() == Some(**accepted))
        {
            if supplied.get(accepted).is_none() {
                supplied.0.push((accepted, value));
            }
        } else {
            unknown = true;
        }
    }
    if unknown && allow_other_keys != Some(true) {
        return Err(reject(ctx, ProgramError::UnknownKeyword));
    }
    Ok(supplied)
}
