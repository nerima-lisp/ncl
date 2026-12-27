use super::*;
use crate::register;

/// A generic function `NAME` of one argument with a method on INTEGER and one
/// on T; returns its name.
fn generic<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [name, parameter] = intern_names(scope, runtime, [("NCL", "CHECKED"), ("NCL", "X")])?;
    let mut entries = scope.root_many(&[]);
    for (class, method) in [("INTEGER", 1), ("T", 2)] {
        let class = scope.intern(runtime, COMMON_LISP, class)?;
        let specializer = make_form(scope, runtime, &[parameter, class])?;
        let specializers = make_form(scope, runtime, &[specializer])?;
        let nil = scope.root(Local::from_word(Word::NIL));
        let method = scope.root(Local::from_word(Word::fixnum(method)));
        let entry = make_form(
            scope,
            runtime,
            &[specializers, nil, nil, method, nil, nil, nil],
        )?;
        dispatch_push_handle(scope, &mut entries, entry);
    }
    let registry = scope.make_list(runtime, &entries)?;
    let key = scope.intern(runtime, "NCL", "%CLOS-METHODS")?;
    set_symbol_plist_property(scope, runtime, name, key, registry)?;
    Ok(name)
}

fn check<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    continuation: ncl_object::Handle<'ctx>,
    supplied: Word,
) -> Result<(), ObjectError> {
    let original = scope.root_many(&[Local::from_word(Word::fixnum(7))]);
    let original = scope.make_list(runtime, &original)?;
    let supplied = scope.root_many(&[Local::from_word(supplied)]);
    require_same_applicable_methods(scope, runtime, continuation, original, &supplied)
}

#[test]
fn changed_arguments_must_keep_the_applicable_methods() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = generic(&mut scope, &runtime)?;
    let method = scope.make_string(&runtime, &['m'])?;
    let methods = [scope.get(method).as_word()];
    let named = methods_with_generic_name(&mut scope, &methods, name);
    assert_eq!(methods_only(&mut scope, &named).len(), 1);
    assert!(remaining_methods(&mut scope, &named).is_empty());
    let continuation = scope.make_list(&runtime, &named)?;
    assert_eq!(
        check(&mut scope, &runtime, continuation, Word::fixnum(8)),
        Ok(())
    );
    assert_eq!(
        check(&mut scope, &runtime, continuation, Word::fixnum(7)),
        Ok(())
    );
    assert!(check(&mut scope, &runtime, continuation, Word::NIL).is_err());

    // The primary methods of a core marker carry the name for :AROUND methods.
    let nil = scope.root(Local::from_word(Word::NIL));
    let fields = scope.root_many(
        &[nil, nil, nil, continuation, nil]
            .map(|field| Local::from_word(scope.get(field).as_word())),
    );
    let core = scope.make_simple_vector(&runtime, &fields)?;
    let around = make_form(&mut scope, &runtime, &[method, core])?;
    for continuation in [core, around] {
        assert!(check(&mut scope, &runtime, continuation, Word::NIL).is_err());
    }

    // A continuation without a name is not checked.
    let unnamed = make_form(&mut scope, &runtime, &[method])?;
    let fields = scope
        .root_many(&[nil, nil, nil, nil].map(|field| Local::from_word(scope.get(field).as_word())));
    let empty_core = scope.make_simple_vector(&runtime, &fields)?;
    for continuation in [nil, unnamed, empty_core] {
        assert_eq!(check(&mut scope, &runtime, continuation, Word::NIL), Ok(()));
    }
    Ok(())
}
