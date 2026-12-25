use super::*;
use crate::register;

const KIND: &str = "%CLASS-MEMO-TEST";

pub(super) fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    Ok((runtime, ctx))
}

/// A standard class with one slot, whose name and initarg are `name` and which
/// has no initform.
pub(super) fn class_with_slot<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    superclass: Word,
    name: Word,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let superclass = scope.root::<Word>(Local::from_word(superclass));
    let descriptor =
        ncl_object::make_simple_vector(scope.context_mut(), runtime, &[name, name, Word::NIL])?;
    let slots = ncl_object::make_simple_vector(scope.context_mut(), runtime, &[descriptor])?;
    let superclass = scope.get(superclass).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        Word::NIL,
        superclass,
        slots,
        Word::NIL,
    )?;
    Ok(scope.root(Local::from_word(class)))
}

/// Whether the memo of `class` had to be computed.
fn computes<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
) -> Result<bool, ObjectError> {
    let mut computed = false;
    let value = class_memo(
        scope,
        runtime,
        KIND,
        &["SHARED-INITIALIZE"],
        class,
        |scope| {
            computed = true;
            let value = root_words(scope, &[Word::fixnum(1)]);
            scope.make_list(runtime, &value)
        },
    )?;
    let value = form_elements(scope.context(), scope.get(value).as_word())?;
    assert_eq!(value, [Word::fixnum(1)]);
    Ok(computed)
}

/// Makes `lambda_list` the one of the only method of SHARED-INITIALIZE, which
/// is specialized on T.
fn define_shared_initialize(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    lambda_list: &[(&str, &str)],
) -> Result<(), ObjectError> {
    let mut parameters = scope.root_many(&[]);
    for (package, name) in lambda_list.iter().copied() {
        let parameter = scope.intern(runtime, package, name)?;
        dispatch_push_handle(scope, &mut parameters, parameter);
    }
    let parameters = scope.make_list(runtime, &parameters)?;
    let names = [("NCL", "X"), (COMMON_LISP, "T"), (COMMON_LISP, "NIL")];
    let [variable, top, nil] = intern_names(scope, runtime, names)?;
    let specializer = make_form(scope, runtime, &[variable, top])?;
    let specializers = make_form(scope, runtime, &[specializer, specializer])?;
    let entry = make_form(
        scope,
        runtime,
        &[specializers, nil, nil, nil, nil, nil, parameters],
    )?;
    let registry = make_form(scope, runtime, &[entry])?;
    let name = scope.intern(runtime, COMMON_LISP, "SHARED-INITIALIZE")?;
    set_method_registry(scope, runtime, name, registry)
}

#[test]
fn a_memo_lasts_until_what_it_depends_on_changes() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let parent = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(501))?;
    let parent_word = scope.get(parent).as_word();
    let child = class_with_slot(&mut scope, &runtime, parent_word, Word::fixnum(502))?;
    for class in [parent, child] {
        assert!(computes(&mut scope, &runtime, class)?);
        assert!(!computes(&mut scope, &runtime, class)?);
    }

    advance_class_generation(&mut scope, &runtime)?;
    assert!(computes(&mut scope, &runtime, child)?);
    assert!(!computes(&mut scope, &runtime, child)?);

    define_shared_initialize(&mut scope, &runtime, &[("NCL", "X"), ("NCL", "Y")])?;
    assert!(computes(&mut scope, &runtime, child)?);
    assert!(!computes(&mut scope, &runtime, child)?);

    let words = [scope.get(child).as_word(), Word::fixnum(502), Word::TRUE];
    set_initfunction_builtin(
        scope.context_mut(),
        &runtime,
        &BuiltinArgs::new(&words),
        &mut MultipleValues::new(),
    )?;
    assert!(computes(&mut scope, &runtime, child)?);
    assert!(!computes(&mut scope, &runtime, child)?);

    let parent_word = scope.get(parent).as_word();
    ncl_object::simple_vector_set(scope.context_mut(), parent_word, CLASS_SLOTS, Word::NIL)?;
    assert!(computes(&mut scope, &runtime, child)?);
    assert!(!computes(&mut scope, &runtime, child)?);
    Ok(())
}

#[test]
fn a_memo_holds_a_bounded_number_of_classes() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let mut classes = scope.root_many(&[]);
    for _ in 0..=CLASS_MEMO_LIMIT {
        let class = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(503))?;
        assert!(computes(&mut scope, &runtime, class)?);
        dispatch_push_handle(&mut scope, &mut classes, class);
    }
    let known = classes.iter().copied().rev().take(1);
    for class in known {
        assert!(!computes(&mut scope, &runtime, class)?);
    }
    let forgotten = classes.iter().copied().take(1);
    for class in forgotten {
        assert!(computes(&mut scope, &runtime, class)?);
    }
    Ok(())
}

#[test]
fn an_incomplete_class_descriptor_is_not_remembered() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let fields = root_words(&mut scope, &[Word::NIL, Word::NIL, Word::NIL]);
    let class = scope.make_simple_vector(&runtime, &fields)?;
    assert!(computes(&mut scope, &runtime, class)?);
    assert!(computes(&mut scope, &runtime, class)?);
    Ok(())
}

#[test]
fn make_instance_follows_the_methods_of_shared_initialize() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let class = class_with_slot(&mut scope, &runtime, Word::NIL, Word::fixnum(504))?;
    let extra = scope.intern(&runtime, "KEYWORD", "EXTRA")?;
    let make = |scope: &mut Scope<'_>, class: Word, extra: Word| {
        let function = runtime
            .function(scope.context_mut(), COMMON_LISP, "MAKE-INSTANCE")
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        let arguments = [class, extra, Word::fixnum(1)];
        runtime.call_builtin(scope.context_mut(), function, &arguments)
    };
    let required = [("NCL", "X"), ("NCL", "Y")];
    let keyword = [
        ("NCL", "X"),
        ("NCL", "Y"),
        (COMMON_LISP, "&KEY"),
        ("NCL", "EXTRA"),
    ];
    let any_keyword = [
        ("NCL", "X"),
        ("NCL", "Y"),
        (COMMON_LISP, "&KEY"),
        (COMMON_LISP, "&ALLOW-OTHER-KEYS"),
    ];
    let cases: [(&[(&str, &str)], bool); 5] = [
        (&required, false),
        (&keyword, true),
        (&required, false),
        (&any_keyword, true),
        (&required, false),
    ];
    for (lambda_list, accepted) in cases {
        define_shared_initialize(&mut scope, &runtime, lambda_list)?;
        for _ in 0..2 {
            let words = [class, extra].map(|handle| scope.get(handle).as_word());
            let [class_word, extra_word] = words;
            let result = make(&mut scope, class_word, extra_word);
            assert_eq!(result.is_ok(), accepted);
        }
    }
    Ok(())
}

/// The function of no arguments that runs `callback`.
pub(super) fn initfunction(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    name: &'static str,
    callback: ncl_object::RustBuiltin,
) -> Result<Word, ObjectError> {
    let implementation = BuiltinImplementation::direct(
        Builtin {
            lambda_list: LambdaList::fixed(&[]),
            convention: ncl_object::BuiltinConvention::Direct(ncl_object::Arity::exact(0)),
        },
        callback,
    );
    let identifier = BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    runtime.register_builtin(scope.context_mut(), identifier, implementation)?;
    runtime
        .function(scope.context_mut(), COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)
}

/// CLHS 4.3.6: the slots that are left follow the new definition of the class.
#[test]
fn an_initform_that_redefines_a_later_initform_takes_effect() -> Result<(), ObjectError> {
    const REDEFINED: &str = "REDEFINED";
    const LATER_SLOT: Word = Word::fixnum(506);
    const OLD: Word = Word::fixnum(1);
    const NEW: Word = Word::fixnum(2);
    let redefine: ncl_object::RustBuiltin = |ctx, runtime, _, values| {
        let class = runtime.class(ctx, REDEFINED).ok_or(ObjectError::Layout)?;
        let function = runtime
            .function(ctx, COMMON_LISP, "%TEST-NEW")
            .ok_or(ObjectError::UndefinedFunction)?;
        let words = [class, LATER_SLOT, function];
        set_initfunction_builtin(ctx, runtime, &BuiltinArgs::new(&words), values)?;
        Ok(OLD)
    };
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    initfunction(&mut scope, &runtime, "%TEST-NEW", |_, _, _, _| Ok(NEW))?;
    let old = initfunction(&mut scope, &runtime, "%TEST-OLD", |_, _, _, _| Ok(OLD))?;
    let first = initfunction(&mut scope, &runtime, "%TEST-REDEFINE", redefine)?;

    let mut descriptors = scope.root_many(&[]);
    for fields in [
        [Word::fixnum(505), Word::NIL, first],
        [LATER_SLOT, Word::NIL, old],
    ] {
        let fields = root_words(&mut scope, &fields);
        let descriptor = scope.make_simple_vector(&runtime, &fields)?;
        dispatch_push_handle(&mut scope, &mut descriptors, descriptor);
    }
    let slots = scope.make_simple_vector(&runtime, &descriptors)?;
    let slots = scope.get(slots).as_word();
    let nil = Word::NIL;
    let class = make_class(scope.context_mut(), &runtime, nil, nil, slots, nil)?;
    runtime.define_class(scope.context_mut(), REDEFINED.to_owned(), class)?;

    let function = runtime
        .function(scope.context_mut(), COMMON_LISP, "MAKE-INSTANCE")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    let instance = runtime.call_builtin(scope.context_mut(), function, &[class])?;
    let instance = Instance::from_word(instance);
    assert_eq!(slot_ref(scope.context(), instance, 0)?, OLD);
    assert_eq!(slot_ref(scope.context(), instance, 1)?, NEW);
    Ok(())
}
