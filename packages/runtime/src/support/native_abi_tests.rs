use std::collections::BTreeMap;

use ncl_codegen::{ConstantName, RuntimeAbi, TYPE_ERROR_EXPECTED_LIST};

use super::NativeAbi;

#[test]
fn list_type_constant_uses_the_function_constant_index() -> Result<(), ncl_object::ObjectError> {
    let object = ncl_object::Runtime::new()?;
    let functions = BTreeMap::new();
    let abi = NativeAbi {
        object: &object,
        functions: &functions,
        undefined_function_stub: 0,
        type_error_list_constant_index: Some(7),
    };
    assert_eq!(
        abi.constant_word_named(ConstantName::new(TYPE_ERROR_EXPECTED_LIST)),
        Some(7)
    );
    assert_eq!(
        abi.constant_word_named(ConstantName::new("function-entry:42")),
        None
    );
    let without_list = NativeAbi {
        type_error_list_constant_index: None,
        ..abi
    };
    assert_eq!(
        without_list.constant_word_named(ConstantName::new(TYPE_ERROR_EXPECTED_LIST)),
        None
    );
    Ok(())
}
