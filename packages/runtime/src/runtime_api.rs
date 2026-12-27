use ncl_object::Word;
use ncl_printer::{PrintOptions, StringSink, write};

#[cfg(test)]
use crate::Evaluation;
use crate::{Runtime, RuntimeFunctionCaller};
impl Runtime {
    #[cfg(test)]
    pub(crate) fn evaluation(&mut self) -> Evaluation<'_> {
        Evaluation {
            context: &mut self.context,
            access: &self.access,
        }
    }

    /// Format a result for the command-line frontend.
    pub fn format_result(&mut self, value: Word) -> String {
        if value == Word::TRUE {
            return "T".to_owned();
        }
        if let Some(number) = value.as_fixnum() {
            return number.to_string();
        }
        let mut sink = StringSink::new();
        let options = PrintOptions::new().with_readably(true);
        if write(&mut self.context, &self.object, value, &mut sink, &options).is_ok() {
            sink.into_string()
        } else {
            format!("0x{:x}", value.bits())
        }
    }
    /// Create a function caller that can invoke this runtime's published code.
    #[must_use]
    pub const fn function_caller(&self) -> RuntimeFunctionCaller {
        RuntimeFunctionCaller
    }
}
