//! IR text of array constants whose element type is the empty type.
use ncl_ir::{
    ArrayElementType, Constant, ConstantIndex, Function, FunctionId, SpecializedArrayElementType,
    StructureKind, parse,
};

fn function() -> Function {
    Function {
        id: FunctionId(1),
        name: "nil-arrays".into(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![
            Constant::Character(0),
            Constant::Structure {
                kind: StructureKind::SpecializedArray {
                    element_type: SpecializedArrayElementType::Nil,
                },
                elements: vec![ConstantIndex(0), ConstantIndex(0)],
            },
            Constant::Structure {
                kind: StructureKind::Array {
                    dimensions: vec![2, 0],
                    element_type: ArrayElementType::Nil,
                },
                elements: Vec::new(),
            },
        ],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    }
}

#[test]
fn nil_array_constants_round_trip_in_ir_text() {
    let function = function();
    assert_eq!(parse(&function.to_string()), Ok(function));
}

#[test]
fn truncated_nil_array_constants_do_not_parse() {
    let text = function().to_string();
    // Each field ends in a comma, so a cut at any but the last one drops fields.
    let ends: Vec<usize> = text.match_indices(',').map(|(end, _)| end).collect();
    let Some((_, cuts)) = ends.split_last() else {
        unreachable!("the text has no fields: {text}")
    };
    assert!(!cuts.is_empty());
    for cut in cuts {
        let (kept, _) = text.split_at(*cut);
        assert!(parse(kept).is_err(), "{kept:?}");
    }
}
