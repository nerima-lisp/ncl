//! Symbol printing.

use ncl_object::{
    FindStatus, ObjectRef, Package, Word, classify_object, get, readtable_offset, symbol_package,
    symbol_value, widetag,
};

use crate::error::PrintError;
use crate::options::{PrintBase, PrintCase};
use crate::print::Printer;

/// The `readtable-case` a symbol name is printed for (CLHS 23.1.2).
#[derive(Clone, Copy)]
enum ReaderCase {
    Upcase,
    Downcase,
    Preserve,
    Invert,
}

impl Printer<'_> {
    /// Print a symbol, with its package prefix and escaping when
    /// `*print-escape*` or `*print-readably*` is true.
    pub fn print_symbol(&mut self, symbol: Word) -> Result<(), PrintError> {
        let escape = self.options.escape() || self.options.readably();
        let constant = constant_name(symbol);
        let name = match constant {
            Some(name) => name.to_owned(),
            None => self.symbol_text(symbol)?,
        };
        if escape {
            let prefix = if constant.is_some() {
                self.constant_prefix(&name)?
            } else {
                self.symbol_prefix(symbol, &name)?
            };
            self.write_str(&prefix)?;
        }
        let (case, base) = (self.options.case(), self.options.base());
        let reader = self.reader_case();
        self.write_str(&render_name(&name, escape, case, reader, base))
    }

    /// The case mode of the readtable that reads the output back: the standard
    /// one for readable output, else the value of `*readtable*`.
    fn reader_case(&mut self) -> ReaderCase {
        if self.options.readably() {
            return ReaderCase::Upcase;
        }
        let mode = self
            .variable("*READTABLE*")
            .and_then(|value| {
                get(
                    &*self.ctx,
                    value,
                    widetag::READTABLE,
                    readtable_offset::CASE,
                )
                .ok()
            })
            .and_then(Word::as_fixnum);
        match mode {
            Some(1) => ReaderCase::Downcase,
            Some(2) => ReaderCase::Preserve,
            Some(3) => ReaderCase::Invert,
            Some(_) | None => ReaderCase::Upcase,
        }
    }

    /// Return the prefix that names a symbol from the current package
    /// (CLHS 22.1.3.3.1).
    pub fn symbol_prefix(&mut self, symbol: Word, name: &str) -> Result<String, PrintError> {
        let home = symbol_package(&*self.ctx, symbol)?;
        if home == Word::NIL {
            return Ok(self.homeless_prefix());
        }
        let home = Package::from_word(home);
        let home_name = home.name(&*self.ctx)?;
        if home_name == Word::NIL {
            return Ok(self.homeless_prefix());
        }
        let home_name = self.string_text(home_name)?;
        if home_name == "KEYWORD" {
            return Ok(":".to_owned());
        }
        if let Some(current) = self.current_package()
            && let Some((found, _)) = current.find_symbol_by_name(self.ctx, name)?
            && found == symbol
        {
            return Ok(String::new());
        }
        let external = matches!(
            home.find_symbol_by_name(self.ctx, name)?,
            Some((_, FindStatus::External))
        );
        let home_name = render_name(
            &home_name,
            true,
            self.options.case(),
            self.reader_case(),
            self.options.base(),
        );
        Ok(home_name + if external { ":" } else { "::" })
    }

    /// The prefix of `NIL` or `T`. These are immediate words that stand for the
    /// COMMON-LISP symbols of the same names, so the package lookup is compared
    /// by home package instead of by identity.
    fn constant_prefix(&mut self, name: &str) -> Result<String, PrintError> {
        let Some(common_lisp) = self.runtime.find_package(&*self.ctx, "COMMON-LISP") else {
            return Ok(String::new());
        };
        let known = Package::from_word(common_lisp).find_symbol_by_name(self.ctx, name)?;
        if known.is_none() {
            return Ok(String::new());
        }
        if let Some(current) = self.current_package()
            && let Some((found, _)) = current.find_symbol_by_name(self.ctx, name)?
            && (constant_name(found).is_some() || symbol_package(&*self.ctx, found)? == common_lisp)
        {
            return Ok(String::new());
        }
        Ok("COMMON-LISP:".to_owned())
    }

    /// The prefix of a symbol without a home package, or whose home package was
    /// deleted.
    fn homeless_prefix(&self) -> String {
        let marked = self.options.gensym() || self.options.readably();
        if marked { "#:" } else { "" }.to_owned()
    }

    /// Return the value of `*package*`, or COMMON-LISP-USER when the variable
    /// does not hold a package.
    fn current_package(&mut self) -> Option<Package> {
        self.package_variable()
            .or_else(|| self.runtime.find_package(&*self.ctx, "COMMON-LISP-USER"))
            .map(Package::from_word)
    }

    fn package_variable(&mut self) -> Option<Word> {
        self.variable("*PACKAGE*")
            .filter(|value| matches!(classify_object(&*self.ctx, *value), ObjectRef::Package(_)))
    }

    /// The value of a `COMMON-LISP` variable, or `None` when it has none.
    fn variable(&mut self, name: &str) -> Option<Word> {
        let common_lisp = self.runtime.find_package(&*self.ctx, "COMMON-LISP")?;
        let (variable, _) = Package::from_word(common_lisp)
            .find_symbol_by_name(self.ctx, name)
            .ok()
            .flatten()?;
        symbol_value(&*self.ctx, variable).ok()
    }
}

/// The name of a symbol that is an immediate word.
fn constant_name(symbol: Word) -> Option<&'static str> {
    if symbol == Word::NIL {
        Some("NIL")
    } else if symbol == Word::TRUE {
        Some("T")
    } else {
        None
    }
}

/// Render a symbol name with `|...|` escaping or case conversion.
fn render_name(
    name: &str,
    escape: bool,
    case: PrintCase,
    reader: ReaderCase,
    base: PrintBase,
) -> String {
    let cased = apply_case(name, case, reader);
    if !escape || !needs_escape(name, &cased, reader, base) {
        return cased;
    }
    let mut text = String::with_capacity(name.len() + 2);
    text.push('|');
    for character in name.chars() {
        if character == '|' || character == '\\' {
            text.push('\\');
        }
        text.push(character);
    }
    text.push('|');
    text
}

/// Convert the case of a name as `*print-case*` and the readtable ask
/// (CLHS 22.1.3.3.2): `*print-case*` applies to the letters the reader would
/// fold, which are the uppercase ones under `:upcase` and the lowercase ones
/// under `:downcase`.
fn apply_case(name: &str, case: PrintCase, reader: ReaderCase) -> String {
    match (reader, case) {
        (ReaderCase::Preserve, _)
        | (ReaderCase::Upcase, PrintCase::Upcase)
        | (ReaderCase::Downcase, PrintCase::Downcase) => name.to_owned(),
        (ReaderCase::Upcase, PrintCase::Downcase) => name.to_lowercase(),
        (ReaderCase::Downcase, PrintCase::Upcase) => name.to_uppercase(),
        (ReaderCase::Invert, _) => invert(name),
        (ReaderCase::Upcase, PrintCase::Capitalize) => {
            capitalize(name, |character, starts_word| {
                if starts_word {
                    character.to_string()
                } else {
                    character.to_lowercase().to_string()
                }
            })
        }
        (ReaderCase::Downcase, PrintCase::Capitalize) => {
            capitalize(name, |character, starts_word| {
                if starts_word {
                    character.to_uppercase().to_string()
                } else {
                    character.to_string()
                }
            })
        }
    }
}

/// Map each character with whether it follows a character that is not
/// alphanumeric.
fn capitalize(name: &str, convert: impl Fn(char, bool) -> String) -> String {
    let mut starts_word = true;
    name.chars()
        .map(|character| {
            let converted = convert(character, starts_word);
            starts_word = !character.is_alphanumeric();
            converted
        })
        .collect()
}

/// Swap the case of a name whose letters all have the same case.
fn invert(name: &str) -> String {
    match (
        name.contains(|character: char| character.is_ascii_uppercase()),
        name.contains(|character: char| character.is_ascii_lowercase()),
    ) {
        (true, false) => name.to_ascii_lowercase(),
        (false, true) => name.to_ascii_uppercase(),
        (true, true) | (false, false) => name.to_owned(),
    }
}

/// The name the reader makes of the unescaped token `text`. It folds ASCII
/// letters only.
fn read_name(text: &str, reader: ReaderCase) -> String {
    match reader {
        ReaderCase::Upcase => text.to_ascii_uppercase(),
        ReaderCase::Downcase => text.to_ascii_lowercase(),
        ReaderCase::Preserve => text.to_owned(),
        ReaderCase::Invert => invert(text),
    }
}

/// Whether `name`, printed as `cased`, must be wrapped in `|...|` to read back
/// unchanged.
fn needs_escape(name: &str, cased: &str, reader: ReaderCase, base: PrintBase) -> bool {
    if name.chars().all(|character| character == '.') {
        return true;
    }
    if read_name(cased, reader) != name {
        return true;
    }
    if name.chars().any(|character| {
        character.is_whitespace()
            || matches!(
                character,
                '|' | '(' | ')' | '\'' | '"' | '`' | ',' | ';' | '#' | '\\' | ':'
            )
    }) {
        return true;
    }
    is_potential_number(name, base.get())
}

/// Whether a name has the syntax of a potential number (CLHS 2.3.1.1).
///
/// Decimal digits count in every base, because a token with a decimal point is
/// decimal. Letters count as digits only in a token without a decimal point.
fn is_potential_number(name: &str, base: u32) -> bool {
    let letters_can_be_digits = !name.contains('.');
    let is_digit = |character: char| {
        character.is_ascii_digit() || (letters_can_be_digits && character.is_digit(base))
    };
    let is_marker = |character: char| character.is_ascii_alphabetic() && !is_digit(character);
    let starts_like_a_number = name.starts_with(|character: char| {
        is_digit(character) || matches!(character, '+' | '-' | '.' | '^' | '_')
    });
    let has_only_number_characters = name.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.' | '/' | '^' | '_')
    });
    let has_marker_beside_a_letter = name.chars().zip(name.chars().skip(1)).any(|(left, right)| {
        left.is_ascii_alphabetic()
            && right.is_ascii_alphabetic()
            && (is_marker(left) || is_marker(right))
    });
    starts_like_a_number
        && has_only_number_characters
        && !has_marker_beside_a_letter
        && !name.ends_with(['+', '-'])
        && name.chars().any(is_digit)
}
