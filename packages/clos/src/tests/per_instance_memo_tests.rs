use super::class_memo_tests::{class_with_slot, setup};
use super::*;

/// How often two lookups for `class` compute the value.
fn computations<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
) -> Result<usize, ObjectError> {
    let computed = std::cell::Cell::new(0);
    for _ in 0..2 {
        let value = instance_memo(
            scope,
            runtime,
            "%INSTANCE-MEMO-TEST",
            &["ALLOCATE-INSTANCE", "SHARED-INITIALIZE"],
            &["SHARED-INITIALIZE"],
            class,
            |scope| {
                computed.set(computed.get() + 1);
                Ok(scope.root(Local::from_word(Word::TRUE)))
            },
        )?;
        assert_eq!(scope.get(value).as_word(), Word::TRUE);
    }
    Ok(computed.get())
}

/// Makes the only method of `generic` one with these specializers.
fn define<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generic: &str,
    specializers: &[ncl_object::Handle<'ctx>],
) -> Result<(), ObjectError> {
    let variable = scope.intern(runtime, "NCL", "X")?;
    let mut parameters = scope.root_many(&[]);
    for specializer in specializers.iter().copied() {
        let parameter = make_form(scope, runtime, &[variable, specializer])?;
        dispatch_push_handle(scope, &mut parameters, parameter);
    }
    let parameters = scope.make_list(runtime, &parameters)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let entry = make_form(scope, runtime, &[parameters, nil, nil, nil, nil, nil, nil])?;
    let registry = make_form(scope, runtime, &[entry])?;
    let name = scope.intern(runtime, COMMON_LISP, generic)?;
    set_method_registry(scope, runtime, name, registry)
}

#[test]
fn a_method_for_one_instance_stops_the_memo_until_it_is_gone() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let class = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(701))?;
    let names = [(COMMON_LISP, "EQL"), (COMMON_LISP, "T")];
    let [eql, top] = intern_names(&mut scope, &runtime, names)?;
    let value = scope.root(Local::from_word(Word::fixnum(702)));
    let one_object = make_form(&mut scope, &runtime, &[eql, value])?;

    let shared = "SHARED-INITIALIZE";
    define(&mut scope, &runtime, shared, &[top, top])?;
    assert_eq!(computations(&mut scope, &runtime, class)?, 1);
    assert_eq!(computations(&mut scope, &runtime, class)?, 0);
    define(&mut scope, &runtime, shared, &[one_object, top])?;
    assert_eq!(computations(&mut scope, &runtime, class)?, 2);
    define(&mut scope, &runtime, shared, &[top, one_object])?;
    assert_eq!(computations(&mut scope, &runtime, class)?, 1);
    define(&mut scope, &runtime, "ALLOCATE-INSTANCE", &[one_object])?;
    assert_eq!(computations(&mut scope, &runtime, class)?, 1);
    Ok(())
}
