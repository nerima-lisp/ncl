//! Symbol printing.

use ncl_object::{
    FindStatus, ObjectRef, Package, Word, classify_object, symbol_package, symbol_value,
};

use crate::error::PrintError;
use crate::options::{PrintBase, PrintCase};
use crate::print::Printer;

impl Printer<'_> {
    /// Print a symbol, with its package prefix and escaping when
    /// `*print-escape*` or `*print-readably*` is true.
    pub fn print_symbol(&mut self, symbol: Word) -> Result<(), PrintError> {
        let escape = self.options.escape() || self.options.readably();
        let name = self.symbol_text(symbol)?;
        if escape {
            let prefix = self.symbol_prefix(symbol, &name)?;
            self.write_str(&prefix)?;
        }
        let (case, base) = (self.options.case(), self.options.base());
        self.write_str(&render_name(&name, escape, case, base))
    }

    /// Return the prefix that names a symbol from the current package
    /// (CLHS 22.1.3.3.1).
    pub fn symbol_prefix(&mut self, symbol: Word, name: &str) -> Result<String, PrintError> {
        let home = symbol_package(&*self.ctx, symbol)?;
        if home == Word::NIL {
            let marked = self.options.gensym() || self.options.readably();
            return Ok(if marked { "#:" } else { "" }.to_owned());
        }
        let home = Package::from_word(home);
        let home_name = self.string_text(home.name(&*self.ctx)?)?;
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
        Ok(home_name + if external { ":" } else { "::" })
    }

    /// Return the value of `*package*`, or COMMON-LISP-USER when the variable
    /// does not hold a package.
    fn current_package(&mut self) -> Option<Package> {
        self.package_variable()
            .or_else(|| self.runtime.find_package(&*self.ctx, "COMMON-LISP-USER"))
            .map(Package::from_word)
    }

    fn package_variable(&mut self) -> Option<Word> {
        let common_lisp = self.runtime.find_package(&*self.ctx, "COMMON-LISP")?;
        let (variable, _) = Package::from_word(common_lisp)
            .find_symbol_by_name(self.ctx, "*PACKAGE*")
            .ok()
            .flatten()?;
        let value = symbol_value(&*self.ctx, variable).ok()?;
        matches!(classify_object(&*self.ctx, value), ObjectRef::Package(_)).then_some(value)
    }
}

/// Render a symbol name with `|...|` escaping or case conversion.
fn render_name(name: &str, escape: bool, case: PrintCase, base: PrintBase) -> String {
    if escape && needs_escape(name, case, base) {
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
    } else {
        apply_case(name, case)
    }
}

fn apply_case(name: &str, case: PrintCase) -> String {
    match case {
        PrintCase::Upcase => name.to_uppercase(),
        PrintCase::Downcase => name.to_lowercase(),
        PrintCase::Capitalize => capitalize(name),
    }
}

fn capitalize(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    let mut at_word_start = true;
    for character in name.chars() {
        if character.is_alphanumeric() {
            if at_word_start {
                result.extend(character.to_uppercase());
            } else {
                result.extend(character.to_lowercase());
            }
            at_word_start = false;
        } else {
            result.push(character);
            at_word_start = true;
        }
    }
    result
}

/// Whether a name must be wrapped in `|...|` to read back unchanged.
///
/// The reader upcases only ASCII letters, whatever `*print-case*` is.
fn needs_escape(name: &str, case: PrintCase, base: PrintBase) -> bool {
    if name.chars().all(|character| character == '.') {
        return true;
    }
    if apply_case(name, case).to_ascii_uppercase() != name {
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
