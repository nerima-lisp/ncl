//! Integration tests for the public initialization registration boundary.

use ncl_object::{
    FunctionObject, Local, ObjectError, Package, Runtime, Scope, ThreadContext, Word,
    make_simple_vector,
};

#[test]
fn registration_preserves_generics_and_installs_update_instance() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;

    let names = [
        "CHANGE-CLASS",
        "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS",
        "MAKE-INSTANCE",
        "INITIALIZE-INSTANCE",
        "SHARED-INITIALIZE",
        "REINITIALIZE-INSTANCE",
    ];
    let before = names.map(|name| runtime.function(&mut ctx, "COMMON-LISP", name));
    assert!(before.iter().all(Option::is_some));

    ncl_clos::initialization::register(&runtime, &mut ctx)?;
    let after = names.map(|name| runtime.function(&mut ctx, "COMMON-LISP", name));
    assert_eq!(before, after);

    let key = Word::fixnum(301);
    let slots = make_simple_vector(&mut ctx, &runtime, &[key])?;
    let class = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        slots,
        Word::fixnum(0),
    )?;
    let make = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-INSTANCE")
        .ok_or(ObjectError::Layout)?;
    let make = FunctionObject::try_from(make)?;
    let instance = runtime.call_builtin(&mut ctx, make, &[class, key, Word::fixnum(11)])?;
    let update = runtime
        .function(&mut ctx, "COMMON-LISP", "UPDATE-INSTANCE")
        .ok_or(ObjectError::Layout)?;
    let update = FunctionObject::try_from(update)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, update, &[instance, key, Word::fixnum(44)]),
        Ok(instance)
    );
    let slot = runtime
        .function(&mut ctx, "COMMON-LISP", "SLOT-VALUE")
        .ok_or(ObjectError::Layout)?;
    let slot = FunctionObject::try_from(slot)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, slot, &[instance, Word::fixnum(0)]),
        Ok(Word::fixnum(44))
    );
    Ok(())
}

#[test]
fn dispatch_rejects_a_name_without_a_method_registry() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let (name, _) =
        Package::from_word(package).intern(&mut ctx, &runtime, "NCL-UNREGISTERED-GENERIC")?;
    let dispatch = runtime
        .function(&mut ctx, "COMMON-LISP", "%CLOS-DISPATCH")
        .ok_or(ObjectError::Layout)?;
    let dispatch = FunctionObject::try_from(dispatch)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, dispatch, &[name, Word::NIL]),
        Err(ObjectError::UndefinedFunction)
    );
    Ok(())
}

#[test]
fn add_method_rejects_a_non_method() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let generic = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-INSTANCE")
        .ok_or(ObjectError::Layout)?;
    let add = runtime
        .function(&mut ctx, "NCL-MOP", "%ADD-METHOD-DEFAULT")
        .ok_or(ObjectError::Layout)?;
    let add = FunctionObject::try_from(add)?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, add, &[generic, Word::fixnum(7)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn initialization_argument_check_rejects_an_unpaired_key() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let args = scope.root_many(&[Local::from_word(Word::fixnum(7))]);
    let accepted = scope.root(Local::from_word(Word::TRUE));
    assert!(
        ncl_clos::check_initialization_arguments(&mut scope, &runtime, &args, accepted).is_err()
    );
    Ok(())
}
