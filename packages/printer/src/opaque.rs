//! Opaque `#<...>` printing for objects without a reader syntax.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, MultipleValues, ObjectError, Parameter, ParameterType,
    Runtime, ThreadContext, Word, make_string,
};

use crate::error::PrintError;
use crate::print::Printer;

impl Printer<'_> {
    /// Print an unreadable object as `#<LABEL 0xADDRESS>`.
    ///
    /// # Errors
    ///
    /// Returns [`PrintError::NotReadable`] when `*print-readably*` is true,
    /// matching the standard's requirement to signal for unreadable objects.
    pub fn print_opaque(&mut self, label: &str, word: Word) -> Result<(), PrintError> {
        if self.options.readably() {
            return Err(PrintError::NotReadable);
        }
        self.write_str("#<")?;
        self.write_str(label)?;
        self.write_char(' ')?;
        self.write_str(&identity(word))?;
        self.write_char('>')
    }
}

/// The identity text that follows the label in `#<...>`.
fn identity(word: Word) -> String {
    format!("{:#x}", word.address())
}

/// Register `NCL-EXT:OBJECT-IDENTITY`, which gives Lisp-defined printing the
/// same identity text as [`Printer::print_opaque`].
pub fn register_object_identity(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    const OBJECT: Parameter = Parameter {
        name: BuiltinName::new("OBJECT"),
        ty: ParameterType::Any,
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("OBJECT-IDENTITY")),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(&[OBJECT]),
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                },
                object_identity,
            ),
        )
        .map(|_| ())
}

fn object_identity(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(0).and_then(|object| {
        let text = identity(object).chars().collect::<Vec<_>>();
        make_string(ctx, runtime, &text)
    })
}
