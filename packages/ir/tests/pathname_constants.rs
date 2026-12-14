//! IR text serialization of pathname constants.
use ncl_ir::{Constant, ConstantIndex, Function, FunctionId, StructureKind, parse};

#[test]
fn pathname_constant_round_trips_in_ir_text() {
    let function = Function {
        id: FunctionId(1),
        name: "pathname".into(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![
            Constant::StringBytes(b"foo".to_vec()),
            Constant::Structure {
                kind: StructureKind::Pathname,
                elements: vec![ConstantIndex(0)],
            },
        ],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    assert_eq!(parse(&function.to_string()), Ok(function));
}
