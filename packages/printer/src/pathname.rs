//! Pathname printing.

use ncl_object::{Instance, ObjectRef, Word, classify_object, instance_class, slot_ref};

use crate::error::PrintError;
use crate::print::Printer;

const NAMESTRING_SLOT: usize = 0;
const VERSION_SLOT: usize = 1;
/// True when the namestring is a type without a name.
const TYPE_ONLY_SLOT: usize = 2;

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
        let readably = self.options.readably();
        if !physical && (!logical || readably) {
            return Ok(false);
        }
        if readably && !self.namestring_reads_back(instance)? {
            return Ok(false);
        }
        let namestring = slot_ref(&*self.ctx, instance, NAMESTRING_SLOT)?;
        if self.options.escape() {
            self.write_str("#P")?;
        }
        self.print_string(namestring)?;
        Ok(true)
    }

    /// Whether `#P` makes the same pathname of the namestring.
    ///
    /// The reader takes `.txt` as a name, not as a type without a name, and
    /// the namestring does not show a version. Only an integer and `:WILD`
    /// count as a loss, because `MERGE-PATHNAMES` fills in `:NEWEST`.
    fn namestring_reads_back(&self, pathname: Instance) -> Result<bool, PrintError> {
        if slot_ref(&*self.ctx, pathname, TYPE_ONLY_SLOT)? != Word::NIL {
            return Ok(false);
        }
        let version = slot_ref(&*self.ctx, pathname, VERSION_SLOT)?;
        if version == Word::NIL {
            return Ok(true);
        }
        let is_keyword = matches!(classify_object(&*self.ctx, version), ObjectRef::Symbol(_));
        Ok(is_keyword && self.symbol_text(version)? != "WILD")
    }
}
