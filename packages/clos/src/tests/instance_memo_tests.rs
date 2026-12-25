use super::class_memo_tests::{class_with_slot, initfunction, setup};
use super::*;
use crate::initialization::read_slot;

fn make(scope: &mut Scope<'_>, runtime: &Runtime, words: &[Word]) -> Result<Word, ObjectError> {
    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, "MAKE-INSTANCE")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    runtime.call_builtin(scope.context_mut(), function, words)
}

/// CLHS 4.3.6: the new definition of a class gives a shared slot another cell.
#[test]
fn an_initarg_of_a_shared_slot_follows_the_class_definition() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let names = [
        ("NCL", "SHARED-SLOT-CLASS"),
        ("NCL", "SHARED"),
        ("KEYWORD", "SHARED"),
        (COMMON_LISP, "NIL"),
    ];
    let [name, slot, initarg, nil] = intern_names(&mut scope, &runtime, names)?;
    let mut previous = None;
    for value in 1..=3 {
        let slots = [SlotSpec {
            name: slot,
            initargs: vec![initarg],
            initform: None,
            readers: Vec::new(),
            writers: Vec::new(),
            accessors: Vec::new(),
            shared: true,
        }];
        defclass_register(&mut scope, &runtime, name, nil, &slots)?;
        for value in [10 * value, value].map(Word::fixnum) {
            let class = runtime
                .class(scope.context_mut(), "SHARED-SLOT-CLASS")
                .ok_or(ObjectError::Layout)?;
            let key = scope.get(initarg).as_word();
            let instance = make(&mut scope, &runtime, &[class, key, value])?;
            let instance = scope.root::<Word>(Local::from_word(instance));
            for known in previous.iter().copied().chain([instance]) {
                let known = Instance::from_word(scope.get(known).as_word());
                assert_eq!(read_slot(scope.context(), known, 0)?, value);
            }
            previous = Some(instance);
        }
    }
    Ok(())
}

#[test]
fn make_instance_follows_the_default_initargs_of_a_superclass() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let key = Word::fixnum(601);
    let parent = class_with_slot(&mut scope, &runtime, Word::NIL, key)?;
    let parent_word = scope.get(parent).as_word();
    let child = class_with_slot(&mut scope, &runtime, parent_word, Word::fixnum(602))?;
    let one = initfunction(&mut scope, &runtime, "%TEST-ONE", |_, _, _, _| {
        Ok(Word::fixnum(1))
    })?;
    let one = scope.root::<Word>(Local::from_word(one));
    let two = initfunction(&mut scope, &runtime, "%TEST-TWO", |_, _, _, _| {
        Ok(Word::fixnum(2))
    })?;
    let two = scope.root::<Word>(Local::from_word(two));
    let key_handle = scope.root(Local::from_word(key));
    for (function, expected) in [(one, 1), (two, 2)] {
        let default = scope.make_cons(&runtime, key_handle, function)?;
        let defaults = make_form(&mut scope, &runtime, &[default])?;
        let [class, defaults] = [parent, defaults].map(|handle| scope.get(handle).as_word());
        let ctx = scope.context_mut();
        ncl_object::simple_vector_set(ctx, class, CLASS_DEFAULT_INITARGS, defaults)?;
        for stress in [false, false, true] {
            scope.context_mut().set_gc_stress(stress);
            let class = scope.get(child).as_word();
            let supplied = [class, key, Word::fixnum(3)];
            let instance = make(&mut scope, &runtime, &supplied)?;
            let value = read_slot(scope.context(), Instance::from_word(instance), 0)?;
            assert_eq!(value, Word::fixnum(3));
            let class = scope.get(child).as_word();
            let instance = make(&mut scope, &runtime, &[class])?;
            let value = read_slot(scope.context(), Instance::from_word(instance), 0)?;
            assert_eq!(value, Word::fixnum(expected));
            scope.context_mut().set_gc_stress(false);
        }
    }
    let class = scope.get(parent).as_word();
    let ctx = scope.context_mut();
    ncl_object::simple_vector_set(ctx, class, CLASS_DEFAULT_INITARGS, Word::NIL)?;
    let class = scope.get(child).as_word();
    let instance = make(&mut scope, &runtime, &[class])?;
    let value = read_slot(scope.context(), Instance::from_word(instance), 0)?;
    assert!(value.is_unbound());
    Ok(())
}
