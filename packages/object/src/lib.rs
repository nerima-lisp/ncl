//! Typed, safe values and runtime state for NCL.
#![expect(
    missing_docs,
    reason = "Public module declarations at this crate root still lack module-level documentation."
)]
pub use context::{ConditionHandlerInvoker, PendingRuntimeErrors};
pub use ncl_sys::{StorageCondition, Word};
mod array_primitives;
mod builtin;
mod builtin_package;
mod character_case;
mod character_name;
mod classify;
mod code;
mod common_lisp_symbols;
pub mod cons;
mod context;
mod control_extensions;
mod float;
mod function;
mod function_call;
mod function_names;
pub(crate) mod gc;
pub mod hash_table;
mod instance;
mod keyword_builtins;
pub mod layout;
mod load;
mod native_invocation;
mod nonlocal;
#[cfg(test)]
mod nonlocal_extra_tests;
mod number;
mod object_access;
mod object_error;
pub mod package;
pub mod place;
mod primitives;
mod registry_extensions;
mod rooted_words;
mod roots;
mod runtime;
pub mod scope;
mod simple_vector;
mod size_limit;
mod stack_reserve;
pub use stack_reserve::check_stack_limit;
mod string;
mod structure;
mod structure_registry;
mod symbol_extensions;
pub mod typed;
pub use array_primitives::{
    ArrayElementType, array_dimensions, make_specialized_array, specialized_array_element_type,
    specialized_array_ref, specialized_array_set, validate_array_element,
};
pub use builtin::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, FunctionObject, KeywordAdapter, LambdaList, LispErrorConverter, MultipleValues,
    NclStatus, Parameter, ParameterType, RegisterFn, RustBuiltin,
};
pub use builtin_package::BuiltinPackage;
pub use character_case::{char_downcase, char_upcase, fold_character_code};
pub use character_name::{char_name, name_char};
pub use classify::{ObjectRef, classify, classify_object, object_widetag};
pub use code::code_slot;
pub use code::{
    CodeObject, code_constants, code_debug, code_entry, code_size, code_stack_map, make_code_object,
};
pub use common_lisp_symbols::intern_standard_common_lisp_symbols;
pub use cons::{rplaca, rplacd};
pub use context::ThreadContext;
pub use float::{ExactReal, ratio_to_f64, real_to_f64};
pub use function::{
    Function, closure_ref, function_entry, function_name, make_closure, make_simple_fun,
    make_value_cell, set_function_name,
};
pub use function::{function_code, function_lambda_list};
pub use function_call::{BuiltinFunctionCaller, FunctionArguments, FunctionCaller};
pub use function_names::function_name_base;
pub use gc::register;
pub use hash_table::eql;
pub use instance::{Instance, change_instance, instance_class, make_instance, slot_ref, slot_set};
pub use layout::{
    array_offset, code_offset, function_offset, instance_offset, number_offset, readtable_offset,
    simple_vector_offset, specialized_array_offset, stream_offset, string_offset, structure_offset,
    symbol_flag, symbol_offset, value_cell_offset, widetag,
};
pub use load::LoadPort;
pub use native_invocation::NativeInvocation;
pub use ncl_sys::ReferenceLayout;
pub use ncl_sys::RootSlot;
pub use ncl_sys::{ThreadLayout, thread_layout};
pub use number::{
    Bignum, Complex, DoubleFloat, Ratio, bignum_limbs, double_value, make_bignum_from_i128,
    make_bignum_from_limbs, make_complex, make_double, make_ratio,
};
pub use number::{bignum_sign, complex_imag, complex_real, ratio_denominator, ratio_numerator};
pub use object_access::{fix, get, put};
pub use object_error::ObjectError;
pub use package::{FindStatus, Package};
pub use place::{PlaceExpander, SetfExpansion};
pub use primitives::{allocate, car, cdr, cdr_then_car, make_cons, make_symbol};
pub use rooted_words::HeapRootedWords;
pub use roots::finish_root;
pub use roots::{
    HeapRootedWord, pop_heap_root, pop_root, push_heap_root, push_root, try_pop_root,
    try_push_root, unregister_heap_root,
};
pub use roots::{
    with_heap_rooted_mut_slice, with_heap_rooted_slice, with_root, with_rooted_slice, with_roots,
};
pub use runtime::Runtime;
pub use scope::{Handle, HandleVec, Local, Scope};
pub use simple_vector::{
    make_simple_vector, simple_vector_length, simple_vector_ref, simple_vector_set,
};
pub use size_limit::{AdmittedCount, SizeLimit};
pub use string::{make_string, string_length, string_ref, string_set};
pub use structure::{
    StructureLayout, make_structure, structure_layout, structure_ref, structure_set,
};
pub use symbol_extensions::{
    bound_symbol_value, cell_owner, cell_symbol, global_symbol_macro, set_symbol_constant,
    set_symbol_macro, set_symbol_package_locked, set_symbol_plist, set_symbol_special,
    set_symbol_special_operator, set_symbol_value, symbol_flags, symbol_function,
    symbol_is_constant, symbol_is_macro, symbol_is_package_locked, symbol_is_special,
    symbol_is_special_operator, symbol_name, symbol_package, symbol_plist, symbol_value,
};
pub use typed::{
    ArithmeticError, Array, CellError, Character, Closure, Cons, ControlError, FileError, Fixnum,
    FromLispArg, FunctionDesignator, Integer, LispError, LispString, List, Number, ObjectErrorKind,
    ObjectType, PackageDesignator, PackageError, ProgramError, Rational, Real, Sequence,
    SimpleVector, SpecializedArray, StreamError, StringDesignator, StringObject, StructureObject,
    Symbol, TypeError, TypedRustBuiltin, WordView,
};
