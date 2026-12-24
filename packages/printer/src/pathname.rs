//! Pathname printing.

use ncl_object::{Instance, Word, instance_class, slot_ref};

use crate::error::PrintError;
use crate::print::Printer;

const NAMESTRING_SLOT: usize = 0;

impl Printer<'_> {
    /// Print a pathname as `#P"namestring"`, or as its bare namestring when
    /// escaping is off. Returns whether `object` was printed.
    ///
    /// The reader makes a physical pathname of every `#P`, so a logical
    /// pathname has no readable form.
    pub fn print_pathname(&mut self, object: Word) -> Result<bool, PrintError> {
        let instance = Instance::from_word(object);
        let class = instance_class(&*self.ctx, instance)?;
        let physical = self.runtime.class(self.ctx, "PATHNAME") == Some(class);
        let logical = self.runtime.class(self.ctx, "LOGICAL-PATHNAME") == Some(class);
        if !physical && (!logical || self.options.readably()) {
            return Ok(false);
        }
        let namestring = slot_ref(&*self.ctx, instance, NAMESTRING_SLOT)?;
        if self.options.escape() {
            self.write_str("#P")?;
        }
        self.print_string(namestring)?;
        Ok(true)
    }
}
