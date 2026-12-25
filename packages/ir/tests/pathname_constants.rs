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

#[test]
fn text_rejects_invalid_array_element_type() {
    let text = "fn @bad ir3 { 0,bad,0,0,1,b,3,10,0,1,0,0,0,5,0,0,0,0, }\n";
    assert_eq!(
        parse(text),
        Err(ncl_ir::ParseError("bad array element type".into()))
    );
}

#[test]
fn text_rejects_non_numeric_array_descriptor_fields() {
    for payload in [
        "0,bad,0,0,1,b,3,q,",
        "0,bad,0,0,1,b,3,0,q,",
        "0,bad,0,0,1,b,3,0,1,q,",
    ] {
        let text = format!("fn @bad ir3 {{ {payload} }}\n");
        assert_eq!(parse(&text), Err(ncl_ir::ParseError("bad integer".into())));
    }
}

#[test]
fn pathname_constant_rejects_an_out_of_range_element_index() {
    let text = "fn @bad ir3 { 0,bad,0,0,1,b,4,1,100000000, }\n";
    assert_eq!(
        parse(text),
        Err(ncl_ir::ParseError("integer out of range".into()))
    );
}

#[test]
fn global_function_constant_round_trips_in_ir_text() {
    let function = Function {
        id: FunctionId(1),
        name: "global-function".into(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![
            Constant::Symbol {
                package: "COMMON-LISP".into(),
                name: "CAR".into(),
            },
            Constant::Structure {
                kind: StructureKind::GlobalFunction,
                elements: vec![ConstantIndex(0)],
            },
        ],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    assert_eq!(parse(&function.to_string()), Ok(function));
}

#[test]
fn global_function_constant_rejects_an_out_of_range_element_index() {
    let text = "fn @bad ir3 { 0,bad,0,0,1,b,5,1,100000000, }\n";
    assert_eq!(
        parse(text),
        Err(ncl_ir::ParseError("integer out of range".into()))
    );
}
