use super::class_memo_tests::{class_with_slot, setup};
use super::*;

type SlotBuiltin = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;

fn run(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    builtin: SlotBuiltin,
    words: &[Word],
) -> Result<Word, ObjectError> {
    let arguments = BuiltinArgs::new(words);
    let values = &mut MultipleValues::new();
    builtin(scope.context_mut(), runtime, &arguments, values)
}

/// CLHS 4.3.7: the slots of a class move when its superclass gets a definition.
#[test]
fn a_slot_position_follows_a_superclass_defined_later() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let names = [
        ("NCL", "WAITING-FOR-SLOTS"),
        ("NCL", "OWN-SLOT"),
        ("NCL", "INHERITED-SLOT"),
        (COMMON_LISP, "STANDARD-OBJECT"),
    ];
    let [name, own, inherited, standard_object] = intern_names(&mut scope, &runtime, names)?;
    let waiting = superclass_named(&mut scope, &runtime, name)?;
    let [waiting, own_word] = [waiting, own].map(|handle| scope.get(handle).as_word());
    let class = class_with_slot(&mut scope, &runtime, waiting, own_word)?;

    let standard_object = scope.get(standard_object).as_word();
    let superclass = class_designator(scope.context_mut(), &runtime, standard_object)?;
    let superclass = scope.root::<Word>(Local::from_word(superclass));
    let slots = [SlotSpec {
        name: inherited,
        initargs: Vec::new(),
        initform: None,
        readers: Vec::new(),
        writers: Vec::new(),
        accessors: Vec::new(),
        shared: false,
    }];
    defclass_register(&mut scope, &runtime, name, superclass, &slots)?;

    let class_word = scope.get(class).as_word();
    let instance = run(
        &mut scope,
        &runtime,
        allocate_instance_builtin,
        &[class_word],
    )?;
    let instance = scope.root::<Word>(Local::from_word(instance));
    for (index, slot) in [inherited, own].into_iter().enumerate() {
        let value = count_word(index + 10)?;
        let [object, slot] = [instance, slot].map(|handle| scope.get(handle).as_word());
        run(
            &mut scope,
            &runtime,
            slot_set_builtin,
            &[object, slot, value],
        )?;
        let stored = slot_ref(scope.context(), Instance::from_word(object), index)?;
        assert_eq!(stored, value);
        let read = run(&mut scope, &runtime, slot_value_builtin, &[object, slot])?;
        assert_eq!(read, value);
    }
    Ok(())
}

/// A copy of the vector of a class is not a class, even after ALLOCATE-INSTANCE
/// accepted the class.
#[test]
fn a_copy_of_an_accepted_class_has_no_instances() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let class = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(901))?;
    for _ in 0..3 {
        let class_word = scope.get(class).as_word();
        let instance = run(
            &mut scope,
            &runtime,
            allocate_instance_builtin,
            &[class_word],
        )?;
        let instance = Instance::from_word(instance);
        let class_word = scope.get(class).as_word();
        assert_eq!(instance_class(scope.context(), instance)?, class_word);
        assert!(slot_ref(scope.context(), instance, 0)?.is_unbound());

        let words = simple_vector_words(scope.context(), class_word)?;
        let words = root_words(&mut scope, &words);
        let copy = scope.make_simple_vector(&runtime, &words)?;
        let copy = scope.get(copy).as_word();
        assert!(run(&mut scope, &runtime, allocate_instance_builtin, &[copy]).is_err());
        advance_class_generation(&mut scope, &runtime)?;
    }
    Ok(())
}
