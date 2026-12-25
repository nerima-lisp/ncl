//! Error paths of the form conversion API.
//!
//! The unregistered context is the only way the identity table's root
//! registration can fail. The remaining cases cover objects the literal set
//! cannot represent and a dotted list.

use ncl_arrays::{ArrayElementType, ArrayOptions, make_array};
use ncl_compiler_front::form::{UninternedTable, list, literal, number_literal};
use ncl_compiler_front::{FormExpander, FrontError, Literal, MacroRegistry};
use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, make_cons, make_instance,
    make_simple_vector, make_symbol, make_value_cell,
};

#[test]
fn deleted_package_error_is_explicit() {
    assert_eq!(
        FrontError::DeletedPackageLiteral.to_string(),
        "deleted package cannot be a literal"
    );
}

#[test]
fn an_unregistered_context_reports_root_failure() {
    let mut ctx = ThreadContext::new();
    let mut table = UninternedTable::new(&mut ctx);
    for result in [
        table.identity(&mut ctx, Word::NIL),
        table.object_identity(&mut ctx, Word::NIL),
        table.specialized_array_identity(&mut ctx, Word::NIL),
    ] {
        assert!(matches!(result, Err(ObjectError::Layout)));
    }
}

#[test]
fn unsupported_objects_are_rejected() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .unwrap_or_else(|| panic!("the common lisp package must exist"));
    assert!(matches!(
        number_literal(&mut ctx, package),
        Err(FrontError::UnsupportedLiteral)
    ));
}

#[test]
fn an_instance_is_rejected_when_the_pathname_class_is_missing() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    let instance = make_instance(&mut ctx, &runtime, Word::fixnum(9), &[])
        .unwrap_or_else(|error| panic!("instance: {error:?}"));
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, instance.as_word()),
        Err(FrontError::UnsupportedLiteral)
    ));
}

#[test]
fn a_symbol_with_a_non_string_name_is_rejected() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    let symbol = make_symbol(&mut ctx, &runtime, Word::fixnum(7))
        .unwrap_or_else(|error| panic!("symbol: {error:?}"));
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, symbol),
        Err(FrontError::Object(_))
    ));
}

#[test]
fn a_package_with_a_non_string_name_is_rejected() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let package = Package::new(&mut ctx, &runtime, "MALFORMED-PACKAGE")
        .unwrap_or_else(|error| panic!("package: {error:?}"));
    ncl_object::put(
        &mut ctx,
        package.as_word(),
        ncl_object::package::NAME,
        Word::fixnum(7),
    )
    .unwrap_or_else(|error| panic!("package name: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, package.as_word()),
        Err(FrontError::Object(_))
    ));
}

#[test]
fn a_dotted_list_is_not_a_proper_list() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let dotted = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
        .unwrap_or_else(|error| panic!("dotted cons: {error:?}"));
    assert!(matches!(
        list(&mut ctx, dotted),
        Err(FrontError::ImproperList)
    ));
}

#[test]
fn malformed_lambda_expressions_report_their_error() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .unwrap_or_else(|| panic!("the common lisp package must exist"));
    let lambda = Package::from_word(package)
        .intern(&mut ctx, &runtime, "LAMBDA")
        .unwrap_or_else(|error| panic!("intern lambda: {error:?}"))
        .0;
    let missing_list = make_cons(&mut ctx, &runtime, lambda, Word::NIL)
        .unwrap_or_else(|error| panic!("lambda form: {error:?}"));
    let wrong_head = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)
        .unwrap_or_else(|error| panic!("non-lambda form: {error:?}"));
    let registry = MacroRegistry::new();
    let mut expander = FormExpander::new(&mut ctx, &runtime, &registry);
    assert!(matches!(
        expander.expand_lambda(Word::NIL),
        Err(FrontError::InvalidOperator { .. })
    ));
    assert!(matches!(
        expander.expand_lambda(wrong_head),
        Err(FrontError::InvalidOperator { .. })
    ));
    assert!(matches!(
        expander.expand_lambda(missing_list),
        Err(FrontError::WrongNumberOfForms { found: 0, .. })
    ));
}

#[test]
fn pathname_instance_rejects_a_non_string_namestring() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let class = Word::fixnum(9);
    runtime
        .define_class(&mut ctx, "PATHNAME", class)
        .unwrap_or_else(|error| panic!("class: {error:?}"));
    let instance = make_instance(&mut ctx, &runtime, class, &[Word::fixnum(7)])
        .unwrap_or_else(|error| panic!("instance: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, instance.as_word()),
        Err(FrontError::Object(_))
    ));
}

#[test]
fn an_unsupported_object_is_rejected_directly_and_as_an_element() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_arrays::register_layouts(&runtime).unwrap_or_else(|error| panic!("layouts: {error:?}"));
    let mut table = UninternedTable::new(&mut ctx);
    let cell = make_value_cell(&mut ctx, &runtime, Word::NIL)
        .unwrap_or_else(|error| panic!("cell: {error:?}"));
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, cell),
        Err(FrontError::UnsupportedLiteral)
    ));
    let vector = make_simple_vector(&mut ctx, &runtime, &[cell])
        .unwrap_or_else(|error| panic!("vector: {error:?}"));
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, vector),
        Err(FrontError::UnsupportedLiteral)
    ));
    let cell = make_value_cell(&mut ctx, &runtime, Word::NIL)
        .unwrap_or_else(|error| panic!("cell: {error:?}"));
    let array = make_array(
        &mut ctx,
        &runtime,
        &[1],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: cell,
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap_or_else(|error| panic!("array: {error:?}"));
    assert!(matches!(
        literal(&mut ctx, &runtime, &mut table, array),
        Err(FrontError::UnsupportedLiteral)
    ));
}

/// Assert that an expander holding constants refers to `object` itself.
fn assert_held(ctx: &mut ThreadContext, runtime: &Runtime, object: Word) {
    let registry = MacroRegistry::new();
    let mut expander = FormExpander::new(ctx, runtime, &registry);
    expander.hold_constants();
    let Ok(Literal::Object { identity }) = expander.datum(object) else {
        panic!("the object must be referred to by identity");
    };
    let held = expander
        .take_objects()
        .map(|(identity, word)| (identity, word.get()))
        .collect::<Vec<_>>();
    assert_eq!(held, [(identity, object)]);
}

#[test]
fn a_holding_expander_refers_to_instances_and_arrays_themselves() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_arrays::register_layouts(&runtime).unwrap_or_else(|error| panic!("layouts: {error:?}"));
    let instance = make_instance(&mut ctx, &runtime, Word::fixnum(9), &[])
        .unwrap_or_else(|error| panic!("instance: {error:?}"));
    assert_held(&mut ctx, &runtime, instance.as_word());
    let cell = make_value_cell(&mut ctx, &runtime, Word::NIL)
        .unwrap_or_else(|error| panic!("cell: {error:?}"));
    let array = make_array(
        &mut ctx,
        &runtime,
        &[1],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: cell,
            adjustable: true,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .unwrap_or_else(|error| panic!("array: {error:?}"));
    assert_held(&mut ctx, &runtime, array);
}

#[test]
fn a_heap_symbol_that_is_nil_or_t_of_common_lisp_converts_to_that_literal() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    let holder = Package::new(&mut ctx, &runtime, "SYMBOL-HOLDER")
        .unwrap_or_else(|error| panic!("package: {error:?}"))
        .as_word();
    let mut table = UninternedTable::new(&mut ctx);
    for (name, expected) in [("NIL", Literal::Nil), ("T", Literal::T)] {
        let symbol = Package::from_word(holder)
            .intern(&mut ctx, &runtime, name)
            .unwrap_or_else(|error| panic!("intern: {error:?}"))
            .0;
        let common_lisp = runtime
            .find_package(&ctx, "COMMON-LISP")
            .unwrap_or_else(|| panic!("the common lisp package must exist"));
        ncl_object::put(
            &mut ctx,
            symbol,
            ncl_object::symbol_offset::PACKAGE,
            common_lisp,
        )
        .unwrap_or_else(|error| panic!("home package: {error:?}"));
        assert!(symbol != Word::NIL && symbol != Word::TRUE);
        let converted = literal(&mut ctx, &runtime, &mut table, symbol)
            .unwrap_or_else(|error| panic!("literal: {error:?}"));
        assert_eq!(converted, expected);
    }
}
