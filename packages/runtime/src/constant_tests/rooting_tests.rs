use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};

use ncl_arrays::array_row_major_ref;
use ncl_ir::{
    ArrayElementType as IrArrayElementType, Constant, ConstantIndex, Function, FunctionId,
    StructureKind,
};
use ncl_object::{
    Complex, ObjectError, Ratio, ThreadContext, Word, car, cdr, complex_imag, complex_real,
    make_string, ratio_denominator, ratio_numerator, simple_vector_ref, string_ref,
};

use crate::Runtime;
use crate::constants::resolve_constant;

#[test]
fn resolving_a_constant_does_not_root_the_previous_constants() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    runtime
        .context
        .thread_access()
        .set_conservative_scan_for_test(false);
    for _ in 0..3 {
        runtime
            .context
            .collect(true)
            .map_err(|error| format!("collect: {error:?}"))?;
    }
    let text = ['x'; 512];
    let mut unrooted = Vec::with_capacity(64);
    for _ in 0..64 {
        let string = make_string(&mut runtime.context, &runtime.object, &text)
            .map_err(|error| format!("string: {error:?}"))?;
        unrooted.push(Cell::new(string));
    }
    runtime.context.set_gc_stress(true);
    resolve_constant(
        &mut runtime.context,
        &runtime.object,
        &Constant::StringBytes(b"next".to_vec()),
        &unrooted,
        &mut HashMap::new(),
        &mut HashMap::new(),
    )
    .map_err(|error| format!("constant: {error:?}"))?;
    runtime.context.set_gc_stress(false);

    let moved = runtime
        .context
        .thread_access()
        .moved_objects_last_gc_for_test();
    assert!(
        moved < unrooted.len() / 2,
        "the collection kept {moved} objects alive"
    );
    Ok(())
}

#[test]
fn constant_references_survive_gc_stress_and_strict_forwarding() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    runtime
        .context
        .thread_access()
        .set_conservative_scan_for_test(false);
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let structure = |kind, elements: &[u32]| Constant::Structure {
        kind,
        elements: elements.iter().copied().map(ConstantIndex).collect(),
    };
    let function = Function {
        id: FunctionId(0),
        name: "constant-references".to_owned(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![
            Constant::StringBytes(b"a".to_vec()),
            Constant::Nil,
            structure(StructureKind::List, &[0, 1]),
            Constant::StringBytes(b"b".to_vec()),
            structure(StructureKind::List, &[3, 2]),
            structure(StructureKind::SimpleVector, &[0, 3, 4]),
            Constant::LiteralObject {
                identity: 1,
                value: ConstantIndex(5),
            },
            Constant::Bignum {
                negative: false,
                limbs: vec![1, 1, 1],
            },
            Constant::Fixnum(3),
            Constant::Ratio {
                numerator: ConstantIndex(7),
                denominator: ConstantIndex(8),
            },
            Constant::DoubleFloat(0.5),
            Constant::DoubleFloat(-2.0),
            Constant::Complex {
                real: ConstantIndex(10),
                imaginary: ConstantIndex(11),
            },
            Constant::Object(ConstantIndex(4)),
            structure(
                StructureKind::Array {
                    dimensions: vec![2],
                    element_type: IrArrayElementType::T,
                },
                &[3, 4],
            ),
        ],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    let table = runtime
        .evaluation()
        .make_constants(
            &function,
            &BTreeMap::new(),
            &mut HashMap::new(),
            &mut HashMap::new(),
        )
        .map_err(|error| format!("constants: {error:?}"))?;
    assert_constant_references(&runtime.context, table)
        .map_err(|error| format!("constant references: {error:?}"))
}

fn assert_constant_references(ctx: &ThreadContext, table: Word) -> Result<(), ObjectError> {
    let constant = |index| simple_vector_ref(ctx, table, index);
    assert_eq!(string_ref(ctx, constant(0)?, 0)?, 'a');
    assert_eq!(string_ref(ctx, constant(3)?, 0)?, 'b');
    let ratio = Ratio::from_word(constant(9)?);
    let complex = Complex::from_word(constant(12)?);
    let references = [
        (car(ctx, constant(2)?)?, constant(0)?),
        (cdr(ctx, constant(2)?)?, Word::NIL),
        (car(ctx, constant(4)?)?, constant(3)?),
        (cdr(ctx, constant(4)?)?, constant(2)?),
        (simple_vector_ref(ctx, constant(5)?, 0)?, constant(0)?),
        (simple_vector_ref(ctx, constant(5)?, 1)?, constant(3)?),
        (simple_vector_ref(ctx, constant(5)?, 2)?, constant(4)?),
        (constant(6)?, constant(5)?),
        (ratio_numerator(ctx, ratio)?, constant(7)?),
        (ratio_denominator(ctx, ratio)?, constant(8)?),
        (complex_real(ctx, complex)?, constant(10)?),
        (complex_imag(ctx, complex)?, constant(11)?),
        (constant(13)?, constant(4)?),
        (array_row_major_ref(ctx, constant(14)?, 0)?, constant(3)?),
        (array_row_major_ref(ctx, constant(14)?, 1)?, constant(4)?),
    ];
    for (index, (actual, expected)) in references.into_iter().enumerate() {
        assert_eq!(actual, expected, "reference {index}");
    }
    Ok(())
}
