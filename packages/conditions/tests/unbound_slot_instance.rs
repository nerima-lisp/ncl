#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! `UNBOUND-SLOT-INSTANCE` reads the instance slot of `UNBOUND-SLOT`
//! conditions and rejects every other object.

use ncl_conditions::condition_from_lisp_error;
use ncl_object::{
    CellError, FunctionObject, HeapRootedWord, LispError, ObjectError, Package, Runtime,
    ThreadContext, Word,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    argument: Word,
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .unwrap();
    runtime.call_builtin(ctx, function, &[argument])
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> HeapRootedWord {
    let package = runtime.ensure_package(ctx, "COMMON-LISP").unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap();
    HeapRootedWord::new(ctx, symbol).unwrap()
}

#[test]
fn the_instance_of_an_unbound_slot_condition_is_returned() {
    let (runtime, mut ctx) = setup();
    let name = symbol(&runtime, &mut ctx, "CAR");
    let instance = Word::fixnum(17);
    let condition = condition_from_lisp_error(
        &mut ctx,
        &runtime,
        LispError::CellError(CellError::UnboundSlot {
            name: name.get(),
            instance,
        }),
    )
    .unwrap();

    assert_eq!(
        call(&runtime, &mut ctx, "UNBOUND-SLOT-INSTANCE", condition),
        Ok(instance)
    );
}

#[test]
fn any_other_object_is_a_type_error_that_names_the_datum() {
    let (runtime, mut ctx) = setup();
    let name = symbol(&runtime, &mut ctx, "CAR");
    let expected_type = symbol(&runtime, &mut ctx, "UNBOUND-SLOT");
    let unbound_variable = condition_from_lisp_error(
        &mut ctx,
        &runtime,
        LispError::CellError(CellError::UnboundVariable { name: name.get() }),
    )
    .unwrap();
    let unbound_variable = HeapRootedWord::new(&ctx, unbound_variable).unwrap();

    for datum in [Word::fixnum(5), Word::NIL, unbound_variable.get()] {
        assert_eq!(
            call(&runtime, &mut ctx, "UNBOUND-SLOT-INSTANCE", datum),
            Err(ObjectError::TypeError)
        );
        let error = ctx.take_pending_condition().unwrap();
        let error = HeapRootedWord::new(&ctx, error).unwrap();
        assert_eq!(
            call(&runtime, &mut ctx, "TYPE-ERROR-DATUM", error.get()),
            Ok(datum)
        );
        assert_eq!(
            call(&runtime, &mut ctx, "TYPE-ERROR-EXPECTED-TYPE", error.get()),
            Ok(expected_type.get())
        );
    }
}
