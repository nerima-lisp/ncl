//! The methods of an initializer decide whether a value is remembered for a class.

use std::cell::Cell;

use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

const NUMBER: Word = Word::fixnum(5);
const INITIALIZER: &str = "SHARED-INITIALIZE";

fn list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    elements: &[Handle<'ctx>],
) -> Result<Handle<'ctx>, ObjectError> {
    let words = elements
        .iter()
        .map(|element| Local::from_word(scope.get(*element).as_word()))
        .collect::<Vec<_>>();
    let words = scope.root_many(&words);
    scope.make_list(runtime, &words)
}

/// Makes `registry` the methods of `INITIALIZER`.
fn set_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    registry: Handle<'ctx>,
) -> Result<(), ObjectError> {
    let key = scope.intern(runtime, "NCL", "%CLOS-METHODS")?;
    let name = scope.intern(runtime, "COMMON-LISP", INITIALIZER)?;
    let plist = list(scope, runtime, &[key, registry])?;
    let [name, plist] = [name, plist].map(|handle| scope.get(handle).as_word());
    ncl_object::set_symbol_plist(scope.context_mut(), name, plist)
}

#[test]
fn a_value_is_remembered_unless_a_method_names_one_object_or_is_malformed()
-> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let nil = Word::NIL;
    let class = ncl_clos::make_class(&mut ctx, &runtime, nil, nil, nil, nil)?;
    let mut scope = Scope::new(&mut ctx);
    let [class, number, nil] =
        [class, NUMBER, nil].map(|word| scope.root::<Word>(Local::from_word(word)));
    let malformed_entry = list(&mut scope, &runtime, &[number])?;

    let eql = scope.intern(&runtime, "COMMON-LISP", "EQL")?;
    let specializer = list(&mut scope, &runtime, &[eql, number])?;
    let parameter = list(&mut scope, &runtime, &[nil, specializer])?;
    let specializers = list(&mut scope, &runtime, &[parameter])?;
    let method = list(&mut scope, &runtime, &[specializers])?;
    let one_object = list(&mut scope, &runtime, &[method])?;

    let refused = Err(ObjectError::TypeError);
    let accepted = Ok(Word::TRUE);
    for (registry, expected, computations) in [
        (number, refused, 0),
        (malformed_entry, refused, 0),
        (one_object, accepted, 2),
        (nil, accepted, 1),
    ] {
        set_methods(&mut scope, &runtime, registry)?;
        let computed = Cell::new(0);
        for _ in 0..2 {
            let value = ncl_clos::instance_memo(
                &mut scope,
                &runtime,
                "%INSTANCE-MEMO-TEST",
                &[INITIALIZER],
                &[INITIALIZER],
                class,
                |scope| {
                    computed.set(computed.get() + 1);
                    Ok(scope.root(Local::from_word(Word::TRUE)))
                },
            );
            assert_eq!(value.map(|value| scope.get(value).as_word()), expected);
        }
        assert_eq!(computed.get(), computations);
    }
    Ok(())
}
