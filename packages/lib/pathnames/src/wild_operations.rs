//! Wildcard matching and namestring translation on pathname designators.

use ncl_object::{
    BuiltinArgs, HeapRootedWords, LambdaList, LispError, MultipleValues, ObjectError, ObjectType,
    Parameter, RootSlot, Runtime, RustBuiltin, ThreadContext, Word, car, cdr, make_string,
    with_root,
};

use crate::components::{Components, matches, translate};
use crate::designator::{Designated, pathname_from_designator, read, string_text};
use crate::file_operations::{define_fixed, define_variadic, invalid_path, parameter};
use crate::keywords::keyword_arguments;
use crate::logical::{
    host_translations, logical_host_registered, logical_pathname_from_namestring,
};
use crate::pathname::{
    current_default_word, default_pathname, keyword_name, pathname_from_components,
    pathname_version_from_designator,
};

/// Logical translations may name another logical host; this bounds the chain.
const TRANSLATION_LIMIT: usize = 16;

const PATHNAME: &[Parameter] = &[parameter("PATHNAME")];
const PATHNAME_AND_WILDCARD: &[Parameter] = &[parameter("PATHNAME"), parameter("WILDCARD")];
const SOURCE_FROM_TO: &[Parameter] = &[
    parameter("SOURCE"),
    parameter("FROM-WILDCARD"),
    parameter("TO-WILDCARD"),
];
const FIELD_KEY: &[Parameter] = &[parameter("FIELD-KEY")];
const DEFAULTS: &[Parameter] = &[parameter("DEFAULTS")];
const HOST: &[Parameter] = &[parameter("HOST")];
const OPTIONS: Parameter = parameter("OPTIONS");

pub fn version_text(
    ctx: &ThreadContext,
    runtime: &Runtime,
    version: Word,
) -> Result<Option<String>, ObjectError> {
    if version == Word::NIL {
        return Ok(None);
    }
    if let Some(name) = keyword_name(ctx, runtime, version)? {
        return Ok(Some(if name == "WILD" { "*".to_owned() } else { name }));
    }
    Ok(Some(version.as_fixnum().map_or_else(
        || version.bits().to_string(),
        |version| version.to_string(),
    )))
}

pub fn designator_components(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Components, ObjectError> {
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        match read(ctx, runtime, word.get())? {
            Designated::Logical(text) => Components::from_logical_namestring(&text),
            Designated::Host { text, type_only } => {
                let version = pathname_version_from_designator(ctx, runtime, word.get())?;
                let version = version_text(ctx, runtime, version)?;
                let components = Components::from_physical(&text, version);
                Ok(if type_only {
                    components.with_type_only()
                } else {
                    components
                })
            }
        }
    })
}

/// The `PATHNAME` or `LOGICAL-PATHNAME` made of `components`.
///
/// `version` is the version of a host pathname. A logical one reads it from its namestring.
pub fn components_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    components: &Components,
    version: Word,
) -> Result<Word, ObjectError> {
    let Some(host) = &components.host else {
        return pathname_from_components(ctx, runtime, components, version);
    };
    let text = components.logical_namestring(host);
    let mut datum = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
    with_root(ctx, &mut datum, |ctx, datum| {
        logical_pathname_from_namestring(ctx, runtime, &text, datum)
    })
}

/// `components` on the host file system, translated when they are logical.
///
/// # Errors
/// Signals `FILE-ERROR` with `datum` when no translation applies.
pub fn host_components(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    components: Components,
    datum: RootSlot<'_>,
) -> Result<Components, ObjectError> {
    translate_logical(ctx, runtime, components)?
        .map_or_else(|| Err(invalid_path(ctx, datum.get())), Ok)
}

/// The `(from to)` pairs registered for `host`.
fn translation_pairs(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    host: &str,
) -> Result<Vec<(Components, Components)>, ObjectError> {
    let mut cursor = host_translations(ctx, runtime, host)?.unwrap_or(Word::NIL);
    let mut words = HeapRootedWords::new(ctx, &[])?;
    while cursor != Word::NIL {
        let entry = car(ctx, cursor)?;
        let from = car(ctx, entry)?;
        let rest = cdr(ctx, entry)?;
        let to = car(ctx, rest)?;
        words.push(ctx, from)?;
        words.push(ctx, to)?;
        cursor = cdr(ctx, cursor)?;
    }
    let mut pairs = Vec::new();
    for pair in words.as_slice().as_chunks::<2>().0 {
        let [from, to] = pair;
        let from = match string_text(ctx, from.get())? {
            Some(text) if !text.contains(':') => Components::from_logical(host, &text),
            Some(_) | None => designator_components(ctx, runtime, from.get())?,
        };
        let to = designator_components(ctx, runtime, to.get())?;
        pairs.push((from, to));
    }
    Ok(pairs)
}

fn translate_logical(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut source: Components,
) -> Result<Option<Components>, ObjectError> {
    for _ in 0..TRANSLATION_LIMIT {
        let Some(host) = source.host.clone() else {
            return Ok(Some(source));
        };
        let translated = translation_pairs(ctx, runtime, &host)?
            .iter()
            .find_map(|(from, to)| translate(&source, from, to));
        let Some(translated) = translated else {
            return Ok(None);
        };
        source = translated;
    }
    Ok(None)
}

const fn not_a_field(ctx: &mut ThreadContext, field: Word) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError {
        datum: field,
        expected: ObjectType::Symbol,
    });
    ObjectError::TypeError
}

fn wild_pathname_p(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let components = designator_components(ctx, runtime, args.required(0)?)?;
    let field = args.get(1).unwrap_or(Word::NIL);
    let wild = if field == Word::NIL {
        components.is_wild()
    } else {
        match keyword_name(ctx, runtime, field)?.as_deref() {
            Some("HOST" | "DEVICE") => false,
            Some("DIRECTORY") => components.has_wild_directory(),
            Some("NAME") => components.has_wild_name(),
            Some("TYPE") => components.has_wild_type(),
            Some("VERSION") => components.has_wild_version(),
            _ => return Err(not_a_field(ctx, field)), // check-added-lines: allow(wildcard) reject values that name no pathname field
        }
    };
    Ok(if wild { Word::TRUE } else { Word::NIL })
}

fn pathname_match_p(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let source = designator_components(ctx, runtime, args.required(0)?)?;
    let wildcard = designator_components(ctx, runtime, args.required(1)?)?;
    Ok(if matches(&source, &wildcard) {
        Word::TRUE
    } else {
        Word::NIL
    })
}

fn translate_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    keyword_arguments(ctx, runtime, args, 3, [])?;
    let source = designator_components(ctx, runtime, args.required(0)?)?;
    let from = designator_components(ctx, runtime, args.required(1)?)?;
    let to = designator_components(ctx, runtime, args.required(2)?)?;
    let Some(translated) = translate(&source, &from, &to) else {
        return Err(invalid_path(ctx, args.required(0)?));
    };
    components_pathname(ctx, runtime, &translated, Word::NIL)
}

fn translate_logical_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    keyword_arguments(ctx, runtime, args, 1, [])?;
    let mut source = args.required(0)?;
    with_root(ctx, &mut source, |ctx, source| {
        let components = designator_components(ctx, runtime, source.get())?;
        if components.host.is_none() {
            return pathname_from_designator(ctx, runtime, source.get());
        }
        let translated = host_components(ctx, runtime, components, source)?;
        components_pathname(ctx, runtime, &translated, Word::NIL)
    })
}

/// The shortest namestring that merges with `defaults` back to `source`.
fn enough(source: &Components, defaults: &Components) -> String {
    if let Some(host) = &source.host {
        return source.logical_namestring(host);
    }
    let below_defaults = (defaults.host.is_none() && source.absolute && defaults.absolute)
        .then(|| source.directory.strip_prefix(defaults.directory.as_slice()))
        .flatten();
    below_defaults.map_or_else(
        || source.physical_namestring(),
        |directory| {
            Components {
                absolute: false,
                directory: directory.to_vec(),
                ..source.clone()
            }
            .physical_namestring()
        },
    )
}

fn enough_namestring(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let source = designator_components(ctx, runtime, args.required(0)?)?;
    let defaults = match args.get(1) {
        Some(defaults) => defaults,
        None => current_default_word(ctx, runtime)?,
    };
    let defaults = if defaults == Word::NIL {
        let path = default_pathname(ctx, runtime)?;
        Components::from_physical(&path.to_string_lossy(), None)
    } else {
        designator_components(ctx, runtime, defaults)?
    };
    let text = enough(&source, &defaults);
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

/// No translation files are searched, so only an already defined host loads.
fn load_logical_pathname_translations(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let host = args.required(0)?;
    let Some(name) = string_text(ctx, host)? else {
        ctx.set_pending_lisp_error(LispError::TypeError {
            datum: host,
            expected: ObjectType::String,
        });
        return Err(ObjectError::TypeError);
    };
    if logical_host_registered(ctx, runtime, &name)? {
        return Ok(Word::NIL);
    }
    Err(invalid_path(ctx, args.required(0)?))
}

/// Register the builtins of this module.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let fixed: [(&str, &'static [Parameter], u8, RustBuiltin); 2] = [
        (
            "PATHNAME-MATCH-P",
            PATHNAME_AND_WILDCARD,
            2,
            pathname_match_p,
        ),
        (
            "LOAD-LOGICAL-PATHNAME-TRANSLATIONS",
            HOST,
            1,
            load_logical_pathname_translations,
        ),
    ];
    for (name, required, arity, callback) in fixed {
        define_fixed(ctx, runtime, name, required, arity, callback)?;
    }
    let variadic: [(&str, LambdaList, RustBuiltin); 4] = [
        (
            "WILD-PATHNAME-P",
            LambdaList::with_optional(PATHNAME, FIELD_KEY),
            wild_pathname_p,
        ),
        (
            "ENOUGH-NAMESTRING",
            LambdaList::with_optional(PATHNAME, DEFAULTS),
            enough_namestring,
        ),
        (
            "TRANSLATE-PATHNAME",
            LambdaList::with_rest(SOURCE_FROM_TO, OPTIONS),
            translate_pathname,
        ),
        (
            "TRANSLATE-LOGICAL-PATHNAME",
            LambdaList::with_rest(PATHNAME, OPTIONS),
            translate_logical_pathname,
        ),
    ];
    for (name, lambda_list, callback) in variadic {
        define_variadic(ctx, runtime, name, lambda_list, callback)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests_wild_operations.rs"]
mod tests;
