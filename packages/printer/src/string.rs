//! String and character printing.

use ncl_object::Word;

use crate::error::PrintError;
use crate::print::Printer;

impl Printer<'_> {
    /// Print a string, escaped when `*print-escape*` is true.
    pub fn print_string(&mut self, string: Word) -> Result<(), PrintError> {
        let text = self.string_text(string)?;
        if !self.options.escape() {
            return self.write_str(&text);
        }
        self.write_char('"')?;
        for character in text.chars() {
            match character {
                '"' => self.write_str("\\\"")?,
                '\\' => self.write_str("\\\\")?,
                other => self.write_char(other)?,
            }
        }
        self.write_char('"')
    }

    /// Print a character as `#\name`, or bare when escaping is off.
    pub fn print_character(&mut self, code: u32) -> Result<(), PrintError> {
        let Some(character) = char::from_u32(code) else {
            return self.write_str("#\\?");
        };
        if !self.options.escape() {
            return self.write_char(character);
        }
        self.write_str("#\\")?;
        match ncl_object::char_name(character).filter(|_| !character.is_ascii_graphic()) {
            Some(name) => self.write_str(name),
            None => self.write_char(character),
        }
    }
}
