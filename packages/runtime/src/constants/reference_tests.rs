use std::collections::{BTreeMap, HashMap};

use ncl_ir::{Constant, ConstantIndex, Function, FunctionId, StructureKind};
use ncl_object::{
    Bignum, Complex, ObjectError, Ratio, Word, bignum_limbs, car, cdr, complex_imag, complex_real,
    ratio_denominator, ratio_numerator, simple_vector_ref, string_ref,
};

use crate::{Runtime, RuntimeError};

fn make_table(runtime: &mut Runtime, constants: Vec<Constant>) -> Result<Word, RuntimeError> {
    let function = Function {
        id: FunctionId(0),
        name: "referencing-constants".to_owned(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants,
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

const fn bignum(low: u32) -> [u32; 3] {
    [low, 0, 1]
}

#[test]
fn referencing_constants_follow_their_operands_through_collections() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let structure = |kind, elements: &[u32]| Constant::Structure {
        kind,
        elements: elements.iter().copied().map(ConstantIndex).collect(),
    };
    let literal = Constant::LiteralObject {
        identity: 7,
        value: ConstantIndex(2),
    };
    let integer = |low| Constant::Bignum {
        negative: false,
        limbs: bignum(low).to_vec(),
    };
    let table = make_table(
        &mut runtime,
        vec![
            Constant::StringBytes(b"object".to_vec()),
            Constant::Object(ConstantIndex(0)),
            Constant::StringBytes(b"literal".to_vec()),
            literal.clone(),
            literal,
            integer(3),
            structure(StructureKind::List, &[5, 0]),
            integer(5),
            structure(StructureKind::SimpleVector, &[7, 5, 6]),
            integer(7),
            Constant::Ratio {
                numerator: ConstantIndex(9),
                denominator: ConstantIndex(7),
            },
            Constant::Complex {
                real: ConstantIndex(10),
                imaginary: ConstantIndex(9),
            },
            Constant::StringBytes(b"last".to_vec()),
        ],
    )?;
    let ctx = &runtime.context;
    let constant = |index| simple_vector_ref(ctx, table, index);
    let (object, literal) = (constant(0)?, constant(2)?);
    let (three, five, seven) = (constant(5)?, constant(7)?, constant(9)?);

    assert_eq!(string_ref(ctx, object, 0)?, 'o');
    assert_eq!(string_ref(ctx, literal, 0)?, 'l');
    assert_eq!(bignum_limbs(ctx, Bignum::from_word(three))?, bignum(3));
    assert_eq!(bignum_limbs(ctx, Bignum::from_word(five))?, bignum(5));
    assert_eq!(bignum_limbs(ctx, Bignum::from_word(seven))?, bignum(7));

    assert_eq!(constant(1)?, object);
    assert_eq!(constant(3)?, literal);
    assert_eq!(constant(4)?, literal);

    let cons = constant(6)?;
    assert_eq!(car(ctx, cons)?, three);
    assert_eq!(cdr(ctx, cons)?, object);

    let vector = constant(8)?;
    assert_eq!(simple_vector_ref(ctx, vector, 0)?, five);
    assert_eq!(simple_vector_ref(ctx, vector, 1)?, three);
    assert_eq!(simple_vector_ref(ctx, vector, 2)?, cons);

    let ratio = constant(10)?;
    assert_eq!(ratio_numerator(ctx, Ratio::from_word(ratio))?, seven);
    assert_eq!(ratio_denominator(ctx, Ratio::from_word(ratio))?, five);

    let complex = constant(11)?;
    assert_eq!(complex_real(ctx, Complex::from_word(complex))?, ratio);
    assert_eq!(complex_imag(ctx, Complex::from_word(complex))?, seven);
    Ok(())
}

#[test]
fn referencing_constants_reject_operands_that_do_not_precede_them() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let (known, unknown) = (ConstantIndex(0), ConstantIndex(1));
    for constant in [
        Constant::Object(unknown),
        Constant::LiteralObject {
            identity: 7,
            value: unknown,
        },
        Constant::Structure {
            kind: StructureKind::List,
            elements: vec![known, unknown],
        },
        Constant::Ratio {
            numerator: unknown,
            denominator: known,
        },
        Constant::Ratio {
            numerator: known,
            denominator: unknown,
        },
        Constant::Complex {
            real: unknown,
            imaginary: known,
        },
        Constant::Complex {
            real: known,
            imaginary: unknown,
        },
    ] {
        let label = format!("{constant:?}");
        let result = make_table(&mut runtime, vec![Constant::Fixnum(1), constant]);
        assert!(
            matches!(result, Err(RuntimeError::Object(ObjectError::Layout))),
            "{label}: {result:?}"
        );
    }
    Ok(())
}
