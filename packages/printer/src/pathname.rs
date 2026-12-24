//! Pathname printing.

use ncl_object::{Instance, Word, instance_class, slot_ref};

use crate::error::PrintError;
use crate::print::Printer;

const PATHNAME_CLASSES: [&str; 2] = ["PATHNAME", "LOGICAL-PATHNAME"];
const NAMESTRING_SLOT: usize = 0;

impl Printer<'_> {
    /// Print a pathname as `#P"namestring"`, or as its bare namestring when
    /// escaping is off. Returns whether `object` was a pathname.
    pub fn print_pathname(&mut self, object: Word) -> Result<bool, PrintError> {
        let instance = Instance::from_word(object);
        let class = instance_class(&*self.ctx, instance)?;
        if !PATHNAME_CLASSES
            .iter()
            .any(|name| self.runtime.class(self.ctx, name) == Some(class))
        {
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
