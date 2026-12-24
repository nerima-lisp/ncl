//! Opaque `#<...>` printing for objects without a reader syntax.

use ncl_conditions::{ConditionIdentifier, ConditionSlotValue, make_typed_condition};
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, MultipleValues, ObjectError, Parameter, ParameterType,
    Runtime, ThreadContext, Word, make_string, with_rooted_slice,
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
            return Err(PrintError::NotReadable(word));
        }
        self.write_str("#<")?;
        self.write_str(label)?;
        self.write_char(' ')?;
        self.write_str(&identity(word))?;
        self.write_char('>')
    }
}

/// The error a builtin returns for `error`. An unreadable object also leaves a
/// `PRINT-NOT-READABLE` condition naming it pending; a runtime without the
/// condition classes has no handler that could receive one.
pub fn builtin_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: &PrintError,
) -> ObjectError {
    match error {
        PrintError::Object(error) => *error,
        PrintError::NotReadable(object) => {
            let raised = with_rooted_slice(ctx, &[*object], |ctx, object| {
                let slots = object
                    .iter()
                    .copied()
                    .map(ConditionSlotValue::from_word)
                    .collect::<Vec<_>>();
                let identifier = ConditionIdentifier::PrintNotReadable;
                if let Ok(condition) = make_typed_condition(ctx, runtime, identifier, &slots) {
                    ctx.set_pending_condition(condition.as_word());
                }
                Ok(ObjectError::Layout)
            });
            match raised {
                Ok(error) | Err(error) => error,
            }
        }
        PrintError::Sink(_) | PrintError::Circularity => ObjectError::Layout,
    }
}

/// Register `COMMON-LISP:PRINT-NOT-READABLE-OBJECT`.
pub fn register_print_not_readable_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    const CONDITION: Parameter = Parameter {
        name: BuiltinName::new("CONDITION"),
        ty: ParameterType::Any,
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("PRINT-NOT-READABLE-OBJECT"),
            ),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(&[CONDITION]),
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                },
                print_not_readable_object,
            ),
        )
        .map(|_| ())
}

fn print_not_readable_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    ncl_conditions::read_builtin_slot(
        ctx,
        runtime,
        args.required(0)?,
        "PRINT-NOT-READABLE",
        "OBJECT",
    )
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
