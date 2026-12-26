//! A malformed method registry is an error each time, and nothing is remembered.

use ncl_object::{Local, ObjectError, Runtime, Scope, ThreadContext, Word};

const NUMBER: Word = Word::fixnum(5);
const INITIALIZER: &str = "SHARED-INITIALIZE";

/// Makes `registry` the methods of `INITIALIZER`.
fn set_methods(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    registry: Word,
) -> Result<(), ObjectError> {
    let registry = scope.root::<Word>(Local::from_word(registry));
    let key = scope.intern(runtime, "NCL", "%CLOS-METHODS")?;
    let name = scope.intern(runtime, "COMMON-LISP", INITIALIZER)?;
    let words = [key, registry].map(|handle| Local::from_word(scope.get(handle).as_word()));
    let words = scope.root_many(&words);
    let plist = scope.make_list(runtime, &words)?;
    let [name, plist] = [name, plist].map(|handle| scope.get(handle).as_word());
    ncl_object::set_symbol_plist(scope.context_mut(), name, plist)
}

#[test]
fn a_malformed_method_registry_is_not_remembered() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime)?;
    let nil = Word::NIL;
    let class = ncl_clos::make_class(&mut ctx, &runtime, nil, nil, nil, nil)?;
    let mut scope = Scope::new(&mut ctx);
    let class = scope.root(Local::from_word(class));
    let entry = ncl_object::make_cons(scope.context_mut(), &runtime, NUMBER, nil)?;
    let [number, entry, nil] =
        [NUMBER, entry, nil].map(|word| scope.root::<Word>(Local::from_word(word)));
    let refused = Err(ObjectError::TypeError);
    for (registry, expected) in [
        (number, refused),
        (number, refused),
        (entry, refused),
        (nil, Ok(Word::TRUE)),
    ] {
        let registry = scope.get(registry).as_word();
        set_methods(&mut scope, &runtime, registry)?;
        let value = ncl_clos::instance_memo(
            &mut scope,
            &runtime,
            "%INSTANCE-MEMO-ERROR-TEST",
            &[INITIALIZER],
            &[INITIALIZER],
            class,
            |scope| Ok(scope.root(Local::from_word(Word::TRUE))),
        );
        assert_eq!(value.map(|value| scope.get(value).as_word()), expected);
    }
    Ok(())
}
