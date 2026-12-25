//! Layout numbers decide a structure type only while each name has one layout.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_object::{Handle, Runtime, Scope, StructureLayout, ThreadContext, Word};

fn define<'scope>(
    runtime: &Runtime,
    scope: &mut Scope<'scope>,
    name: Handle<'scope, Word>,
    parent: Option<StructureLayout>,
) -> StructureLayout {
    let layout = runtime.register_structure_layout(0).expect("layout");
    let name = scope.get(name).as_word();
    runtime
        .register_structure_class_with_parent(
            scope.context_mut(),
            layout,
            parent,
            name,
            Word::fixnum(7),
        )
        .expect("class");
    layout
}

fn ask<'scope>(
    runtime: &Runtime,
    scope: &Scope<'scope>,
    name: Handle<'scope, Word>,
    layout: StructureLayout,
) -> Option<bool> {
    let name = scope.get(name).as_word();
    runtime.structure_type_by_layout(scope.context(), name, layout)
}

#[test]
fn layout_numbers_answer_until_a_name_is_registered_again() {
    let runtime = Runtime::new().expect("runtime");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("register");
    let mut scope = Scope::new(&mut ctx);
    let base = scope.intern(&runtime, "NCL", "BASE").expect("intern");
    let kid = scope.intern(&runtime, "NCL", "KID").expect("intern");
    let base_layout = define(&runtime, &mut scope, base, None);
    let kid_layout = define(&runtime, &mut scope, kid, Some(base_layout));
    let anonymous = runtime.register_structure_layout(0).expect("layout");

    assert_eq!(ask(&runtime, &scope, base, kid_layout), Some(true));
    assert_eq!(ask(&runtime, &scope, kid, base_layout), Some(false));
    assert_eq!(ask(&runtime, &scope, base, anonymous), None);
    assert_eq!(
        runtime.structure_type_by_layout(scope.context(), Word::fixnum(1), base_layout),
        None
    );

    let redefined = define(&runtime, &mut scope, base, None);
    assert_eq!(ask(&runtime, &scope, base, redefined), None);
    assert_eq!(ask(&runtime, &scope, base, base_layout), None);
    assert_eq!(ask(&runtime, &scope, kid, redefined), None);
    assert_eq!(ask(&runtime, &scope, kid, kid_layout), Some(true));
}
