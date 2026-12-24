//! Token reading: symbol and number tokens, escapes, and package prefixes.

mod package_marker;

use ncl_object::{
    ObjectError, ObjectRef, Package, Runtime, StringObject, ThreadContext, Word, classify_object,
    make_string, pop_root, push_root, string_length, string_ref, symbol_name, symbol_package,
    symbol_value,
};
use ncl_packages::PackageOperations;

use crate::error::ReadError;
use crate::number::parse_number;
use crate::reader::{
    ReadBase, ReadOptions, ReadSuppression, current_read_suppression, is_read_suppressed,
};
use crate::readtable::{
    CustomMacroKind, ReadtableCase, SyntaxKind, readtable_from_word, syntax_kind,
};
use package_marker::{Marker, TokenParts, split_marker};

/// One character in a token and whether it was introduced by an escape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TokenChar {
    character: char,
    escaped: bool,
}

impl TokenChar {
    #[must_use]
    const fn new(character: char, escaped: bool) -> Self {
        Self { character, escaped }
    }

    #[must_use]
    /// Return the source character.
    pub const fn character(self) -> char {
        self.character
    }

    #[must_use]
    /// Return whether the character was introduced by an escape.
    pub const fn is_escaped(self) -> bool {
        self.escaped
    }
}

/// A lexical token, retaining escape information for every character.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Token {
    characters: Vec<TokenChar>,
    ends_with_empty_multiple_escape: bool,
    has_empty_multiple_escape: bool,
}

impl Token {
    fn from_parts(
        chars: Vec<char>,
        escaped: Vec<bool>,
        ends_with_empty_multiple_escape: bool,
        has_empty_multiple_escape: bool,
    ) -> Self {
        let characters = chars
            .into_iter()
            .zip(escaped)
            .map(|(character, escaped)| TokenChar::new(character, escaped))
            .collect();
        Self {
            characters,
            ends_with_empty_multiple_escape,
            has_empty_multiple_escape,
        }
    }

    #[must_use]
    /// Borrow the token characters.
    pub fn characters(&self) -> &[TokenChar] {
        &self.characters
    }

    /// Whether the token contains an escape, even one around no characters.
    #[must_use]
    pub fn has_escape(&self) -> bool {
        self.has_empty_multiple_escape || self.any_escaped()
    }

    #[must_use]
    fn any_escaped(&self) -> bool {
        self.ends_with_empty_multiple_escape || self.characters.iter().any(|c| c.escaped)
    }

    /// Split this token into package and name components.
    fn split(&self) -> Result<TokenParts, ReadError> {
        split_marker(&self.characters, self.ends_with_empty_multiple_escape)
    }

    /// Fold a token component according to the readtable case.
    #[must_use]
    /// Case-fold a token component without changing escaped characters.
    pub fn fold_name(&self, range: &std::ops::Range<usize>, case: ReadtableCase) -> String {
        let case = match case {
            ReadtableCase::Invert => self.invert_direction(),
            ReadtableCase::Upcase | ReadtableCase::Downcase | ReadtableCase::Preserve => case,
        };
        range
            .clone()
            .filter_map(|index| self.characters.get(index))
            .map(|character| {
                if character.is_escaped() {
                    character.character()
                } else {
                    fold_char(character.character(), case)
                }
            })
            .collect()
    }

    /// `:invert` changes case only when every unescaped cased character of the
    /// whole token has the same case (CLHS 23.1.2).
    fn invert_direction(&self) -> ReadtableCase {
        let unescaped = || {
            self.characters
                .iter()
                .filter(|c| !c.is_escaped())
                .map(|c| c.character())
        };
        match (
            unescaped().any(|c| c.is_ascii_uppercase()),
            unescaped().any(|c| c.is_ascii_lowercase()),
        ) {
            (true, false) => ReadtableCase::Downcase,
            (false, true) => ReadtableCase::Upcase,
            (true, true) | (false, false) => ReadtableCase::Preserve,
        }
    }
}

/// Read the raw characters and escape flags of one token, or `None` at end of
/// input.
///
/// The caller has already established that the next character begins a token.
/// `rt` is a rooted slot holding the active readtable word; it is re-read
/// before every use so a collection that moves the readtable cannot leave a
/// stale value.
pub fn read_token_chars(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn crate::input::CharSource,
    rt: &ncl_object::HeapRootedWord,
) -> Result<Option<Token>, ReadError> {
    let mut chars: Vec<char> = Vec::new();
    let mut escaped: Vec<bool> = Vec::new();
    let mut empty_multiple_escape_position = None;
    while let Some(next) = source.peek_char(ctx, runtime)? {
        let kind = syntax_kind(ctx, readtable_from_word(rt.get())?, next)?;
        match kind {
            SyntaxKind::Constituent if has_invalid_trait(next) => {
                source.read_char(ctx, runtime)?;
                return Err(ReadError::InvalidConstituent(next));
            }
            SyntaxKind::Constituent
            | SyntaxKind::NonTerminatingMacro
            | SyntaxKind::CustomMacro(CustomMacroKind::NonTerminating) => {
                source.read_char(ctx, runtime)?;
                chars.push(next);
                escaped.push(false);
            }
            SyntaxKind::SingleEscape => {
                source.read_char(ctx, runtime)?;
                let Some(esc) = source.read_char(ctx, runtime)? else {
                    return Err(ReadError::UnexpectedEof);
                };
                chars.push(esc);
                escaped.push(true);
            }
            SyntaxKind::MultipleEscape => {
                source.read_char(ctx, runtime)?;
                let start = chars.len();
                read_multiple_escape(ctx, runtime, source, rt, &mut chars)?;
                if chars.len() == start {
                    empty_multiple_escape_position = Some(start);
                }
                escaped.resize(chars.len(), true);
            }
            SyntaxKind::Whitespace
            | SyntaxKind::TerminatingMacro
            | SyntaxKind::Invalid
            | SyntaxKind::CustomMacro(CustomMacroKind::Terminating) => break,
        }
    }
    let ends_with_empty_multiple_escape = empty_multiple_escape_position == Some(chars.len());
    if chars.is_empty() && !ends_with_empty_multiple_escape {
        return Ok(None);
    }
    Ok(Some(Token::from_parts(
        chars,
        escaped,
        ends_with_empty_multiple_escape,
        empty_multiple_escape_position.is_some(),
    )))
}

/// Append the characters up to the closing multiple escape, whose opening one
/// has just been consumed. A single escape still quotes the character after it.
fn read_multiple_escape(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn crate::input::CharSource,
    rt: &ncl_object::HeapRootedWord,
    chars: &mut Vec<char>,
) -> Result<(), ReadError> {
    loop {
        let ch = source
            .read_char(ctx, runtime)?
            .ok_or(ReadError::UnexpectedEof)?;
        let kind = syntax_kind(ctx, readtable_from_word(rt.get())?, ch)?;
        if kind == SyntaxKind::MultipleEscape {
            return Ok(());
        }
        if kind == SyntaxKind::SingleEscape {
            let quoted = source.read_char(ctx, runtime)?;
            chars.push(quoted.ok_or(ReadError::UnexpectedEof)?);
        } else {
            chars.push(ch);
        }
    }
}

/// Whether `ch` has the invalid constituent trait (CLHS figure 2-8), so that it
/// may appear in a token only when escaped.
const fn has_invalid_trait(ch: char) -> bool {
    matches!(ch, '\u{8}' | '\t' | '\n' | '\u{c}' | '\r' | ' ' | '\u{7f}')
}

/// Read one token (a number or a symbol), or `None` at end of input.
pub fn read_token(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn crate::input::CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
) -> Result<Option<Word>, ReadError> {
    let Some(token) = read_token_chars(ctx, runtime, source, rt)? else {
        return Ok(None);
    };
    if is_read_suppressed(ctx, runtime, opts)? {
        return Ok(Some(Word::NIL));
    }
    let raw_chars: Vec<char> = token.characters().iter().map(|c| c.character()).collect();
    let any_escaped = token.any_escaped();
    let read_base = opts.read_base();
    let base = if read_base.is_dynamic() {
        let default_base = read_base.value();
        opts.cached_read_base().unwrap_or(default_base)
    } else {
        read_base.value()
    };
    if !any_escaped && !token.has_empty_multiple_escape && raw_chars.iter().all(|c| *c == '.') {
        return Err(ReadError::InvalidSymbolToken(raw_chars.iter().collect()));
    }
    if !any_escaped
        && let Some(number) =
            parse_number(ctx, runtime, &raw_chars, base, opts.default_float_format())?
    {
        return Ok(Some(number));
    }
    intern_symbol(ctx, runtime, runtime, &token, opts, rt).map(Some)
}

pub fn refresh_read_suppression(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    opts: &ReadOptions,
) -> Result<(), ReadError> {
    if opts.read_suppression() == ReadSuppression::Dynamic {
        opts.cache_read_suppression(current_read_suppression(ctx, runtime)?);
    }
    Ok(())
}

pub fn refresh_dynamic_reader_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    opts: &ReadOptions,
) -> Result<(), ReadError> {
    if opts.read_base().is_dynamic() {
        opts.cache_read_base(current_read_base(ctx, runtime)?);
    }
    refresh_read_suppression(ctx, runtime, opts)
}

fn current_read_base(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<u32, ReadError> {
    let symbol = intern_common_lisp(ctx, runtime, "*READ-BASE*")?;
    let symbol = ncl_object::HeapRootedWord::new(ctx, symbol)?;
    let value = symbol_value(ctx, symbol.get())?;
    let ObjectRef::Fixnum(value) = classify_object(ctx, value) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let Ok(value) = u32::try_from(value) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let Ok(base) = ReadBase::new(value) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    Ok(base.value())
}

/// Case-fold a single constituent character.
const fn fold_char(ch: char, case: ReadtableCase) -> char {
    match case {
        ReadtableCase::Upcase => ch.to_ascii_uppercase(),
        ReadtableCase::Downcase => ch.to_ascii_lowercase(),
        // `Token::fold_name` resolves `:invert` to one of the other modes.
        ReadtableCase::Preserve | ReadtableCase::Invert => ch,
    }
}

/// Package lookup boundary for token interpretation.
trait PackageResolver {
    fn resolve_package(
        &self,
        ctx: &mut ThreadContext,
        name: &crate::PackageName,
        current_package: Option<&crate::PackageName>,
    ) -> Result<Option<Word>, ReadError>;
}

impl PackageResolver for Runtime {
    fn resolve_package(
        &self,
        ctx: &mut ThreadContext,
        name: &crate::PackageName,
        current_package: Option<&crate::PackageName>,
    ) -> Result<Option<Word>, ReadError> {
        if let Some(current) = current_package
            && let Some(mut package) = self.find_package(ctx, current.as_str())
        {
            let package_token = push_root(ctx, &mut package);
            let local = (|| {
                let nickname = make_string(ctx, self, &name.as_str().chars().collect::<Vec<_>>())?;
                Package::from_word(package)
                    .resolve_local_nickname(ctx, StringObject::from_word(nickname))
                    .map(|package| package.map(Package::as_word))
            })();
            let _ = pop_root(ctx, package_token);
            let local = local.map_err(ReadError::from)?;
            if let Some(package) = local {
                return Ok(Some(package));
            }
        }
        Ok(self.find_package(ctx, name.as_str()))
    }
}

/// Intern a token as a symbol, applying package-prefix resolution and case.
fn intern_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    resolver: &impl PackageResolver,
    token: &Token,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
) -> Result<Word, ReadError> {
    let case = readtable_from_word(rt.get())?.case_mode(ctx)?;
    let parts = token.split()?;
    let symbol_name = token.fold_name(parts.name(), case);
    let package_name = match parts.marker() {
        Marker::None => opts
            .current_package()
            .map_or("COMMON-LISP-USER", crate::PackageName::as_str)
            .to_owned(),
        Marker::Keyword => "KEYWORD".to_owned(),
        Marker::Named => token.fold_name(parts.package(), case),
        Marker::PackageObject => {
            let name = token.fold_name(parts.package(), case);
            let package_name = crate::PackageName::new(name.clone())?;
            let package = resolver
                .resolve_package(ctx, &package_name, opts.current_package())?
                .ok_or_else(|| ReadError::PackageNotFound(name.clone()))?;
            return Ok(package);
        }
    };
    let package_name_value = crate::PackageName::new(package_name.clone())?;
    let mut package = resolver
        .resolve_package(ctx, &package_name_value, opts.current_package())?
        .ok_or_else(|| ReadError::PackageNotFound(package_name.clone()))?;
    if runtime.awaits_gray_protocol(ctx, Package::from_word(package))? {
        let root = ncl_object::HeapRootedWord::new(ctx, package)?;
        runtime.load_gray_protocol(ctx)?;
        package = root.get();
    }
    let package_token = push_root(ctx, &mut package);
    let result = Package::from_word(package)
        .intern(ctx, runtime, &symbol_name)
        .and_then(|(symbol, _)| {
            if is_common_lisp_nil(ctx, symbol)? {
                Ok(Word::NIL)
            } else {
                Ok(symbol)
            }
        });
    let _ = pop_root(ctx, package_token);
    result.map_err(ReadError::from)
}

fn is_common_lisp_nil(ctx: &ThreadContext, symbol: Word) -> Result<bool, ncl_object::ObjectError> {
    let package = symbol_package(ctx, symbol)?;
    if package == Word::NIL
        || !string_is(ctx, Package::from_word(package).name(ctx)?, "COMMON-LISP")?
    {
        return Ok(false);
    }
    string_is(ctx, symbol_name(ctx, symbol)?, "NIL")
}

fn string_is(
    ctx: &ThreadContext,
    string: Word,
    expected: &str,
) -> Result<bool, ncl_object::ObjectError> {
    let length = string_length(ctx, string)?;
    if length != expected.chars().count() {
        return Ok(false);
    }
    expected
        .chars()
        .enumerate()
        .try_fold(true, |matches, (index, expected)| {
            Ok(matches && string_ref(ctx, string, index)? == expected)
        })
}

/// Intern a reader-generated symbol in the `COMMON-LISP` package.
pub fn intern_common_lisp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ReadError> {
    intern_in(ctx, runtime, "COMMON-LISP", name)
}

/// Intern a reader-generated symbol in the package named `package`.
pub fn intern_in(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<Word, ReadError> {
    let mut package = runtime
        .find_package(ctx, package)
        .ok_or_else(|| ReadError::PackageNotFound(package.to_owned()))?;
    let package_token = push_root(ctx, &mut package);
    let result = Package::from_word(package)
        .intern(ctx, runtime, name)
        .map(|(symbol, _)| symbol);
    let _ = pop_root(ctx, package_token);
    result.map_err(ReadError::from)
}
