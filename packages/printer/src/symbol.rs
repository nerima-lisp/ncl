//! Symbol printing.

use ncl_object::{
    FindStatus, ObjectRef, Package, Word, classify_object, symbol_package, symbol_value,
};

use crate::error::PrintError;
use crate::options::PrintCase;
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
        self.write_str(&render_name(&name, escape, self.options.case()))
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
fn render_name(name: &str, escape: bool, case: PrintCase) -> String {
    if escape && needs_escape(name) {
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
fn needs_escape(name: &str) -> bool {
    if name.is_empty() || name == "." {
        return true;
    }
    // The reader upcases, so only an uppercase name reads back without bars.
    if name.to_uppercase() != name {
        return true;
    }
    if name.chars().any(|character| {
        character.is_whitespace()
            || matches!(
                character,
                '|' | '(' | ')' | '\'' | '"' | '`' | ',' | ';' | '#' | '\\'
            )
    }) {
        return true;
    }
    name.chars().any(|character| character.is_ascii_digit())
        && name
            .chars()
            .all(|character| character.is_ascii_digit() || matches!(character, '+' | '-' | '.'))
}
