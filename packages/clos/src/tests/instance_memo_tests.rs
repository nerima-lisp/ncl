use super::class_memo_tests::{class_with_slot, initfunction, setup};
use super::*;
use crate::initialization::read_slot;

fn make(scope: &mut Scope<'_>, runtime: &Runtime, words: &[Word]) -> Result<Word, ObjectError> {
    run(scope, runtime, "MAKE-INSTANCE", words)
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
    ];
    let [name, slot, initarg] = intern_names(&mut scope, &runtime, names)?;
    let parent = runtime.class(scope.context_mut(), "STANDARD-OBJECT").ok_or(ObjectError::Layout)?;
    let parent = scope.root::<Word>(Local::from_word(parent));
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
        defclass_register(&mut scope, &runtime, name, parent, &slots)?;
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

fn run(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    name: &str,
    words: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    runtime.call_builtin(scope.context_mut(), function, words)
}

/// The initform of the first slot moves the instance to another class, whose
/// own cell then holds the shared second slot.
#[test]
fn a_shared_slot_follows_an_initform_that_changes_the_class() -> Result<(), ObjectError> {
    const NEW_CLASS: &str = "CHANGED-CLASS";
    const FIRST: Word = Word::fixnum(701);
    const SHARED: Word = Word::fixnum(702);
    let change: ncl_object::RustBuiltin = |ctx, runtime, _, _| {
        let mut scope = Scope::new(ctx);
        let variable = scope.intern(runtime, "NCL", "CHANGED-INSTANCE")?;
        let class = runtime
            .class(scope.context_mut(), NEW_CLASS)
            .ok_or(ObjectError::Layout)?;
        let variable = scope.get(variable).as_word();
        let instance = ncl_object::symbol_value(scope.context(), variable)?;
        run(&mut scope, runtime, "CHANGE-CLASS", &[instance, class])?;
        Ok(Word::fixnum(1))
    };
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let change = initfunction(&mut scope, &runtime, "%TEST-CHANGE", change)?;
    let change = scope.root::<Word>(Local::from_word(change));
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let parent = runtime.class(scope.context_mut(), "STANDARD-OBJECT").ok_or(ObjectError::Layout)?;
    let parent = scope.root::<Word>(Local::from_word(parent));
    let mut cells = Vec::new();
    let mut classes = Vec::new();
    for initform in [change, nil] {
        // check-added-lines: allow(unbound) a new shared slot is unbound
        let unbound = scope.root::<Word>(Local::from_word(Word::UNBOUND));
        let cell = scope.make_cons(&runtime, unbound, nil)?;
        let [initform, cell_word] = [initform, cell].map(|handle| scope.get(handle).as_word());
        let first = root_words(&mut scope, &[FIRST, Word::NIL, initform]);
        let shared = root_words(&mut scope, &[SHARED, SHARED, Word::NIL, cell_word]);
        let first = scope.make_simple_vector(&runtime, &first)?;
        let shared = scope.make_simple_vector(&runtime, &shared)?;
        let mut descriptors = scope.root_many(&[]);
        dispatch_push_handle(&mut scope, &mut descriptors, first);
        dispatch_push_handle(&mut scope, &mut descriptors, shared);
        let slots = scope.make_simple_vector(&runtime, &descriptors)?;
        let slots = scope.get(slots).as_word();
        let none = Word::NIL;
        let superclass = scope.get(parent).as_word();
        let class = make_class(scope.context_mut(), &runtime, none, superclass, slots, none)?;
        cells.push(cell);
        classes.push(scope.root::<Word>(Local::from_word(class)));
    }
    let ([old_class, new_class], [old_cell, new_cell]) = (classes.as_slice(), cells.as_slice())
    else {
        return Err(ObjectError::Layout);
    };
    let new_class = scope.get(*new_class).as_word();
    runtime.define_class(scope.context_mut(), NEW_CLASS.to_owned(), new_class)?;

    let class = scope.get(*old_class).as_word();
    // check-added-lines: allow(unbound) slots without a value
    let slots = [Word::UNBOUND; 2];
    let instance = make_instance(scope.context_mut(), &runtime, class, &slots)?;
    let instance = scope.root::<Word>(Local::from_word(instance));
    let variable = scope.intern(&runtime, "NCL", "CHANGED-INSTANCE")?;
    let [variable, word] = [variable, instance].map(|handle| scope.get(handle).as_word());
    ncl_object::set_symbol_value(scope.context_mut(), variable, word)?;
    let words = [word, Word::TRUE, SHARED, Word::fixnum(5)];
    run(&mut scope, &runtime, "SHARED-INITIALIZE", &words)?;

    let values = [*old_cell, *new_cell].map(|cell| car(scope.context(), scope.get(cell).as_word()));
    let [old_value, new_value] = values;
    assert!(old_value?.is_unbound());
    assert_eq!(new_value?, Word::fixnum(5));
    Ok(())
}

/// CLHS 4.3.7: a class has no instances before its superclasses are defined,
/// so MAKE-INSTANCE refuses it, each time, before it runs a default initarg.
#[test]
fn a_class_that_waits_for_a_superclass_never_runs_a_default_initarg() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let key = Word::fixnum(801);
    let name = scope.intern(&runtime, "NCL", "WAITING-CLASS")?;
    let waiting = superclass_named(&mut scope, &runtime, name)?;
    let superclass = scope.get(waiting).as_word();
    let class = class_with_slot(&mut scope, &runtime, superclass, key)?;
    let refused = initfunction(&mut scope, &runtime, "%TEST-REFUSED", |_, _, _, _| {
        Err(ObjectError::UndefinedFunction)
    })?;
    let refused = scope.root::<Word>(Local::from_word(refused));
    let one = initfunction(&mut scope, &runtime, "%TEST-ONE", |_, _, _, _| {
        Ok(Word::fixnum(1))
    })?;
    let one = scope.root::<Word>(Local::from_word(one));
    set_default_initarg(&mut scope, &runtime, class, key, refused)?;
    for _ in 0..2 {
        let class = scope.get(class).as_word();
        let made = make(&mut scope, &runtime, &[class]);
        assert!(made.is_err_and(|error| error != ObjectError::UndefinedFunction));
    }

    let standard_object = scope.intern(&runtime, COMMON_LISP, "STANDARD-OBJECT")?;
    let name_word = scope.get(standard_object).as_word();
    let superclass = class_designator(scope.context_mut(), &runtime, name_word)?;
    let superclass = scope.root::<Word>(Local::from_word(superclass));
    defclass_register(&mut scope, &runtime, name, superclass, &[])?;
    set_default_initarg(&mut scope, &runtime, class, key, one)?;
    for _ in 0..2 {
        let class = scope.get(class).as_word();
        let instance = make(&mut scope, &runtime, &[class])?;
        let value = read_slot(scope.context(), Instance::from_word(instance), 0)?;
        assert_eq!(value, Word::fixnum(1));
    }
    Ok(())
}

/// Makes `thunk` compute the only default initarg of `class`.
fn set_default_initarg<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: ncl_object::Handle<'scope>,
    key: Word,
    thunk: ncl_object::Handle<'scope>,
) -> Result<(), ObjectError> {
    let key = scope.root(Local::from_word(key));
    let default = scope.make_cons(runtime, key, thunk)?;
    let defaults = make_form(scope, runtime, &[default])?;
    let [class, defaults] = [class, defaults].map(|handle| scope.get(handle).as_word());
    ncl_object::simple_vector_set(scope.context_mut(), class, CLASS_DEFAULT_INITARGS, defaults)
}
