use super::setters::{
    aref_set_builtin, bit_set_builtin, fill_pointer_set_builtin, row_major_aref_set_builtin,
    sbit_set_builtin, setf_aref_builtin, setf_bit_builtin, setf_sbit_builtin,
};
use super::vector::{bit_vector_p_builtin, simple_bit_vector_p_builtin, vector_builtin};
use super::{
    ARRAY, DIMENSIONS, ELEMENT, ENVIRONMENT, EXTENSION, INDEX, LambdaList, OPTIONS, ObjectError,
    RESULT, Runtime, TYPE_SPECIFIER, ThreadContext, VALUE, adjust_array_builtin,
    adjustable_array_p_builtin, aref_builtin, array_dimension_builtin, array_dimensions_builtin,
    array_displacement_builtin, array_element_type_builtin, array_has_fill_pointer_p_builtin,
    array_in_bounds_builtin, array_rank_builtin, array_row_major_index_builtin,
    array_total_size_builtin, arrayp_builtin, bit_and_builtin, bit_andc1_builtin,
    bit_andc2_builtin, bit_builtin, bit_eqv_builtin, bit_ior_builtin, bit_nand_builtin,
    bit_nor_builtin, bit_not_builtin, bit_orc1_builtin, bit_orc2_builtin, bit_xor_builtin,
    fill_pointer_builtin, make_array_builtin, register_one, register_one_ncl,
    row_major_aref_builtin, sbit_builtin, simple_vector_p_builtin, svref_builtin,
    svref_set_builtin, upgraded_array_element_type_builtin, vector_pop_builtin,
    vector_push_builtin, vector_push_extend_builtin, vectorp_builtin,
};
use ncl_object::{
    HeapRootedWord, Package, RustBuiltin, Word, set_symbol_constant, set_symbol_value,
};

pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_arrays(runtime, ctx)?;
    register_bits(runtime, ctx)?;
    register_setters(runtime, ctx)?;
    register_setf_functions(runtime, ctx)
}

fn register_arrays(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let common_lisp = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    for (name, value) in [
        ("ARRAY-RANK-LIMIT", 8),
        ("ARRAY-DIMENSION-LIMIT", 1024),
        ("ARRAY-TOTAL-SIZE-LIMIT", 1024),
    ] {
        let (symbol, _) = Package::from_word(common_lisp).intern(ctx, runtime, name)?;
        set_symbol_value(ctx, symbol, Word::fixnum(value))?;
        set_symbol_constant(ctx, symbol, true)?;
    }
    register_one(
        runtime,
        ctx,
        "MAKE-ARRAY",
        LambdaList::with_rest(&[DIMENSIONS], OPTIONS),
        make_array_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "AREF",
        LambdaList::with_rest(&[ARRAY], INDEX),
        aref_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ROW-MAJOR-AREF",
        LambdaList::fixed(&[ARRAY, INDEX]),
        row_major_aref_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "SVREF",
        LambdaList::fixed(&[ARRAY, INDEX]),
        svref_builtin,
    )?;
    register_one_ncl(
        runtime,
        ctx,
        "AREF-SET",
        LambdaList::with_rest(&[ARRAY], INDEX),
        aref_set_builtin,
    )?;
    register_one_ncl(
        runtime,
        ctx,
        "SVREF-SET",
        LambdaList::fixed(&[ARRAY, INDEX, VALUE]),
        svref_set_builtin,
    )?;
    register_array_properties(runtime, ctx)?;
    register_array_operations(runtime, ctx)
}

fn register_array_properties(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> Result<(), ObjectError> {
    register_one(
        runtime,
        ctx,
        "ARRAYP",
        LambdaList::fixed(&[ARRAY]),
        arrayp_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "VECTORP",
        LambdaList::fixed(&[ARRAY]),
        vectorp_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "SIMPLE-VECTOR-P",
        LambdaList::fixed(&[ARRAY]),
        simple_vector_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "SIMPLE-BIT-VECTOR-P",
        LambdaList::fixed(&[ARRAY]),
        simple_bit_vector_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-VECTOR-P",
        LambdaList::fixed(&[ARRAY]),
        bit_vector_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-RANK",
        LambdaList::fixed(&[ARRAY]),
        array_rank_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-DIMENSION",
        LambdaList::fixed(&[ARRAY, INDEX]),
        array_dimension_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-DIMENSIONS",
        LambdaList::fixed(&[ARRAY]),
        array_dimensions_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-TOTAL-SIZE",
        LambdaList::fixed(&[ARRAY]),
        array_total_size_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-IN-BOUNDS-P",
        LambdaList::with_rest(&[ARRAY], INDEX),
        array_in_bounds_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ADJUSTABLE-ARRAY-P",
        LambdaList::fixed(&[ARRAY]),
        adjustable_array_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-HAS-FILL-POINTER-P",
        LambdaList::fixed(&[ARRAY]),
        array_has_fill_pointer_p_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "FILL-POINTER",
        LambdaList::fixed(&[ARRAY]),
        fill_pointer_builtin,
    )?;
    Ok(())
}

fn register_array_operations(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> Result<(), ObjectError> {
    register_one(
        runtime,
        ctx,
        "VECTOR",
        LambdaList::with_rest(&[], ELEMENT),
        vector_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ADJUST-ARRAY",
        LambdaList::with_rest(&[ARRAY, DIMENSIONS], OPTIONS),
        adjust_array_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "VECTOR-PUSH",
        LambdaList::fixed(&[ELEMENT, ARRAY]),
        vector_push_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "VECTOR-PUSH-EXTEND",
        LambdaList::with_optional(&[ELEMENT, ARRAY], &[EXTENSION]),
        vector_push_extend_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "VECTOR-POP",
        LambdaList::fixed(&[ARRAY]),
        vector_pop_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-ELEMENT-TYPE",
        LambdaList::fixed(&[ARRAY]),
        array_element_type_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "UPGRADED-ARRAY-ELEMENT-TYPE",
        LambdaList::with_optional(&[TYPE_SPECIFIER], &[ENVIRONMENT]),
        upgraded_array_element_type_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-DISPLACEMENT",
        LambdaList::fixed(&[ARRAY]),
        array_displacement_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "ARRAY-ROW-MAJOR-INDEX",
        LambdaList::with_rest(&[ARRAY], INDEX),
        array_row_major_index_builtin,
    )?;
    Ok(())
}

fn register_bits(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    register_one(
        runtime,
        ctx,
        "BIT",
        LambdaList::with_rest(&[ARRAY], INDEX),
        bit_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "SBIT",
        LambdaList::with_rest(&[ARRAY], INDEX),
        sbit_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-AND",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_and_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-ANDC1",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_andc1_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-ANDC2",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_andc2_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-EQV",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_eqv_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-IOR",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_ior_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-NAND",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_nand_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-NOR",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_nor_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-NOT",
        LambdaList::with_optional(&[ARRAY], &[RESULT]),
        bit_not_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-ORC1",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_orc1_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-ORC2",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_orc2_builtin,
    )?;
    register_one(
        runtime,
        ctx,
        "BIT-XOR",
        LambdaList::with_optional(&[ARRAY, INDEX], &[RESULT]),
        bit_xor_builtin,
    )?;
    Ok(())
}

fn register_setters(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    for (name, list, function) in [
        (
            "BIT-SET",
            LambdaList::with_rest(&[ARRAY], INDEX),
            bit_set_builtin as RustBuiltin,
        ),
        (
            "SBIT-SET",
            LambdaList::with_rest(&[ARRAY], INDEX),
            sbit_set_builtin,
        ),
        (
            "FILL-POINTER-SET",
            LambdaList::fixed(&[ARRAY, VALUE]),
            fill_pointer_set_builtin,
        ),
        (
            "ROW-MAJOR-AREF-SET",
            LambdaList::fixed(&[ARRAY, INDEX, VALUE]),
            row_major_aref_set_builtin,
        ),
    ] {
        register_one_ncl(runtime, ctx, name, list, function)?;
    }
    Ok(())
}

/// Define the `(setf accessor)` functions that `(setf (apply #'accessor ...))`
/// calls.
fn register_setf_functions(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    for (accessor, name, list, function) in [
        (
            "AREF",
            "SETF-AREF-FUNCTION",
            LambdaList::with_rest(&[VALUE, ARRAY], INDEX),
            setf_aref_builtin as RustBuiltin,
        ),
        (
            "BIT",
            "SETF-BIT-FUNCTION",
            LambdaList::with_rest(&[VALUE, ARRAY], INDEX),
            setf_bit_builtin,
        ),
        (
            "SBIT",
            "SETF-SBIT-FUNCTION",
            LambdaList::with_rest(&[VALUE, ARRAY], INDEX),
            setf_sbit_builtin,
        ),
    ] {
        register_one_ncl(runtime, ctx, name, list, function)?;
        let setter = runtime
            .function(ctx, "NCL-EXT", name)
            .ok_or(ObjectError::Layout)?;
        let setter = HeapRootedWord::new(ctx, setter)?;
        let common_lisp = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        let (accessor, _) = Package::from_word(common_lisp).intern(ctx, runtime, accessor)?;
        runtime.set_setf_function(ctx, accessor, setter.get())?;
    }
    Ok(())
}
