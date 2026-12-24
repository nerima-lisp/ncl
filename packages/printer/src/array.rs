//! Array and vector printing.

use ncl_arrays::{array_element_type, array_row_major_ref, is_string, vector_length};
use ncl_object::{
    ArrayElementType, ObjectError, ThreadContext, Word, array_dimensions, simple_vector_length,
    simple_vector_ref, specialized_array_ref,
};

use crate::circle::specialized_length;
use crate::error::PrintError;
use crate::print::Printer;

impl Printer<'_> {
    /// Print a simple vector as `#(element ...)`.
    pub fn print_simple_vector(&mut self, vector: Word) -> Result<(), PrintError> {
        if !self.options.array() {
            return self.print_opaque("VECTOR", vector);
        }
        let length = simple_vector_length(self.ctx, vector)?;
        self.write_str("#(")?;
        let indent = self.column;
        self.print_elements(indent, length, |printer, index| {
            let value = simple_vector_ref(&*printer.ctx, vector, index)?;
            printer.print(value)
        })?;
        self.write_char(')')
    }

    /// Print a specialized array as `#*bits` or `#(element ...)`.
    ///
    /// `ncl-object` exposes no length accessor, so the length comes from the
    /// probe in [`crate::circle::specialized_length`].
    pub fn print_specialized_array(&mut self, array: Word) -> Result<(), PrintError> {
        if !self.options.array() {
            return self.print_opaque("ARRAY", array);
        }
        if let Some(length) = bit_vector_length(&*self.ctx, array) {
            return self.print_bit_vector(array, length);
        }
        let length = specialized_length(&*self.ctx, array);
        self.write_str("#(")?;
        let indent = self.column;
        self.print_elements(indent, length, |printer, index| {
            let value = specialized_array_ref(&*printer.ctx, array, index)?;
            printer.print(value)
        })?;
        self.write_char(')')
    }

    /// Print a non-simple array as `#*bits`, `#(element ...)`, `#0Aelement`, or
    /// `#nA` followed by one nested list per dimension (CLHS 22.1.3.8).
    pub fn print_array(&mut self, array: Word) -> Result<(), PrintError> {
        if !self.options.array() {
            return self.print_opaque("ARRAY", array);
        }
        if let Some(length) = bit_vector_length(&*self.ctx, array) {
            return self.print_bit_vector(array, length);
        }
        let mut dimensions = array_dimensions(&*self.ctx, array)?;
        if let [length] = dimensions.as_mut_slice() {
            *length = vector_length(&*self.ctx, array)?;
        }
        if self.options.readably() && loses_dimensions(&dimensions) {
            return Err(PrintError::NotReadable(array));
        }
        match dimensions.len() {
            1 => self.write_char('#')?,
            rank => self.write_str(&format!("#{rank}A"))?,
        }
        self.print_array_contents(array, &dimensions, 0)
    }

    /// Print the active elements of a bit vector as `#*` and one digit per bit
    /// (CLHS 22.1.3.6). `*print-length*` does not apply.
    fn print_bit_vector(&mut self, vector: Word, length: usize) -> Result<(), PrintError> {
        let mut text = String::from("#*");
        for index in 0..length {
            let bit = array_row_major_ref(&*self.ctx, vector, index)?;
            text.push(if bit == Word::fixnum(0) { '0' } else { '1' });
        }
        self.write_str(&text)
    }

    /// Print the contents spanned by `dimensions`, starting at the row-major
    /// index `offset`. Each nested list counts as one `*print-level*` level.
    fn print_array_contents(
        &mut self,
        array: Word,
        dimensions: &[usize],
        offset: usize,
    ) -> Result<(), PrintError> {
        let Some((&length, inner)) = dimensions.split_first() else {
            let value = array_row_major_ref(&*self.ctx, array, offset)?;
            return self.print(value);
        };
        let stride: usize = inner.iter().product();
        self.write_char('(')?;
        let indent = self.column;
        self.print_elements(indent, length, |printer, index| {
            let offset = offset + index * stride;
            if inner.is_empty() {
                return printer.print_array_contents(array, inner, offset);
            }
            if printer.level_reached() {
                return printer.write_char('#');
            }
            printer.depth += 1;
            let result = printer.print_array_contents(array, inner, offset);
            printer.depth -= 1;
            result
        })?;
        self.write_char(')')
    }

    /// Print `length` elements separated by spaces or pretty line breaks.
    ///
    /// `element` prints the element at an index. `*print-length*` and
    /// `NCL-EXT:*PRINT-VECTOR-LENGTH*` print `...` once their limit is reached.
    pub fn print_elements(
        &mut self,
        indent: usize,
        length: usize,
        mut element: impl FnMut(&mut Self, usize) -> Result<(), PrintError>,
    ) -> Result<(), PrintError> {
        let limit = self
            .options
            .vector_length()
            .or_else(|| self.options.length());
        let limit = limit.map(crate::options::NonNegative::get);
        for index in 0..length {
            if let Some(limit) = limit
                && index == limit
            {
                if index > 0 {
                    self.write_char(' ')?;
                }
                return self.write_str("...");
            }
            if index > 0 {
                self.separator(indent)?;
            }
            element(self, index)?;
        }
        Ok(())
    }
}

/// Whether the nested lists of an array do not show its dimensions: those after
/// a dimension of zero read back as zero.
fn loses_dimensions(dimensions: &[usize]) -> bool {
    dimensions
        .iter()
        .skip_while(|length| **length != 0)
        .any(|length| *length != 0)
}

/// Return the active length of a bit vector, or `None` for any other object.
pub fn bit_vector_length(ctx: &ThreadContext, object: Word) -> Option<usize> {
    if array_element_type(ctx, object) != Ok(ArrayElementType::Bit) {
        return None;
    }
    vector_length(ctx, object).ok()
}

/// The active characters of a string, simple or not.
///
/// # Errors
///
/// Returns [`ObjectError::TypeError`] when `object` is not a string.
pub fn string_characters(ctx: &ThreadContext, object: Word) -> Result<Vec<char>, ObjectError> {
    if !is_string(ctx, object) {
        return Err(ObjectError::TypeError);
    }
    (0..vector_length(ctx, object)?)
        .map(|index| {
            array_row_major_ref(ctx, object, index)?
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)
        })
        .collect()
}
