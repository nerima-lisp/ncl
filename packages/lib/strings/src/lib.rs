//! Characters, strings, and the NCL-UNICODE data boundary.

mod unicode_data;

mod builtins {
    use crate::unicode_data;
    use ncl_arrays::{
        array_row_major_ref, array_row_major_set, is_string, make_filled_vector, vector_length,
    };
    use ncl_object::{
        Arity, ArrayElementType, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier,
        BuiltinImplementation, BuiltinName, BuiltinPackage, Character, LambdaList, LispError,
        MultipleValues, ObjectError, ObjectType, Package, Parameter, ParameterType, ProgramError,
        Runtime, ThreadContext, Word, char_downcase, char_upcase, set_symbol_constant,
        set_symbol_value, simple_vector_length, simple_vector_ref,
    };

    include!("builtins/character.rs");
    include!("builtins/unicode.rs");
    include!("builtins/string_helpers.rs");
    include!("builtins/string_ops.rs");
    include!("builtins/string_compare.rs");
    include!("builtins/register.rs");
}

pub use builtins::{general_category, register};

#[cfg(test)]
#[path = "tests/units.rs"]
mod tests;
