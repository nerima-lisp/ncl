use std::collections::{BTreeMap, HashMap};

use ncl_arrays::array_element_type;
use ncl_ir::{
    ArrayElementType as IrArrayElementType, Constant, ConstantIndex, Function, FunctionId,
    SpecializedArrayElementType, StructureKind,
};
use ncl_object::{ArrayElementType, ObjectError, Word, array_dimensions, simple_vector_ref};

use crate::{Runtime, RuntimeError};

fn make_table(runtime: &mut Runtime, constants: &[Constant]) -> Result<Word, RuntimeError> {
    let function = Function {
        id: FunctionId(0),
        name: "constants-that-fail".to_owned(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: constants.to_vec(),
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    runtime.evaluation().make_constants(
        &function,
        &BTreeMap::new(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    )
}

fn structure(kind: StructureKind, elements: &[u32]) -> Constant {
    Constant::Structure {
        kind,
        elements: elements.iter().copied().map(ConstantIndex).collect(),
    }
}

fn array(dimensions: &[usize], element_type: IrArrayElementType, elements: &[u32]) -> Constant {
    let dimensions = dimensions.to_vec();
    structure(
        StructureKind::Array {
            dimensions,
            element_type,
        },
        elements,
    )
}

const NIL_VECTOR: StructureKind = StructureKind::SpecializedArray {
    element_type: SpecializedArrayElementType::Nil,
};

#[test]
fn nil_array_constants_keep_their_dimensions() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let constants = [
        Constant::Character(0),
        structure(NIL_VECTOR, &[0, 0, 0]),
        array(&[2, 0], IrArrayElementType::Nil, &[]),
        array(&[1, 2], IrArrayElementType::Nil, &[0, 0]),
    ];
    let table = make_table(&mut runtime, &constants)?;
    for (index, dimensions) in [(1, vec![3]), (2, vec![2, 0]), (3, vec![1, 2])] {
        let array = simple_vector_ref(&runtime.context, table, index)?;
        // check-added-lines: allow(panic) test-only assertions
        assert_eq!(
            array_element_type(&runtime.context, array),
            Ok(ArrayElementType::Nil)
        );
        // check-added-lines: allow(panic) test-only assertions
        assert_eq!(array_dimensions(&runtime.context, array), Ok(dimensions));
    }
    Ok(())
}

#[test]
fn array_constants_reject_elements_of_another_type() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let bits = StructureKind::SpecializedArray {
        element_type: SpecializedArrayElementType::Bit,
    };
    for constant in [
        array(&[2], IrArrayElementType::Bit, &[1, 0]),
        array(&[2], IrArrayElementType::Bit, &[0, 1]),
        structure(bits, &[0]),
    ] {
        let constants = [Constant::Character(97), Constant::Fixnum(1), constant];
        let table = make_table(&mut runtime, &constants);
        // check-added-lines: allow(panic) test-only assertions
        assert!(table.is_err(), "{constants:?}");
    }
    Ok(())
}

#[test]
fn each_failed_allocation_of_a_constant_is_reported() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let constants = [
        Constant::Fixnum(1),
        Constant::Fixnum(3),
        Constant::StringBytes(b"text".to_vec()),
        Constant::SingleFloat(1.5),
        Constant::DoubleFloat(2.5),
        Constant::Bignum {
            negative: true,
            limbs: vec![1, 2, 3],
        },
        Constant::Ratio {
            numerator: ConstantIndex(0),
            denominator: ConstantIndex(1),
        },
        Constant::Complex {
            real: ConstantIndex(0),
            imaginary: ConstantIndex(1),
        },
        Constant::UninternedSymbol {
            identity: 1,
            name: "LOOSE".to_owned(),
        },
        structure(StructureKind::List, &[0, 1]),
        structure(StructureKind::SimpleVector, &[0, 1]),
        structure(NIL_VECTOR, &[0]),
        array(&[1, 1], IrArrayElementType::T, &[0]),
    ];
    for failures in 0..256 {
        let access = runtime.context.thread_access();
        access
            .set_fail_allocation_after_for_test(failures)
            .map_err(ObjectError::Storage)?;
        let table = make_table(&mut runtime, &constants);
        let access = runtime.context.thread_access();
        access
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ObjectError::Storage)?;
        if table.is_ok() {
            // check-added-lines: allow(panic) test-only assertions
            assert!(failures > 8, "only {failures} allocations were needed");
            return Ok(());
        }
    }
    Err(ObjectError::Layout.into())
}
