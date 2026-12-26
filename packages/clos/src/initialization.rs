//! Typed adapters for the standard CLOS instance initialization protocol.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinFunctionCaller, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, Instance, LambdaList, LispError, MultipleValues, ObjectError,
    ObjectRef, ObjectType, Parameter, ParameterType, ProgramError, Runtime, ThreadContext, Word,
    classify_object, make_instance as allocate_instance, simple_vector_length, simple_vector_ref,
    slot_ref, slot_set,
};
use ncl_object::{Handle, HandleVec, Local, Scope};

const CLASS_KIND: usize = 3;
const CLASS_SLOTS: usize = 2;
const CLASS_EFFECTIVE_SLOTS: usize = 4;
const CLASS_DEFAULT_INITARGS: usize = 7;

const CLASS_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("CLASS"),
    ty: ParameterType::Any,
};
const INSTANCE_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("INSTANCE"),
    ty: ParameterType::Any,
};
const SLOT_NAMES_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("SLOT-NAMES"),
    ty: ParameterType::Any,
};
const INITARGS_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("INITARGS"),
    ty: ParameterType::Any,
};

const MAKE_INSTANCE_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(&[CLASS_ARGUMENT], INITARGS_ARGUMENT),
    convention: ncl_object::BuiltinConvention::Adapted,
};
const INITIALIZE_INSTANCE_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(&[INSTANCE_ARGUMENT], INITARGS_ARGUMENT),
    convention: ncl_object::BuiltinConvention::Adapted,
};
const SHARED_INITIALIZE_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(
        &[INSTANCE_ARGUMENT, SLOT_NAMES_ARGUMENT],
        INITARGS_ARGUMENT,
    ),
    convention: ncl_object::BuiltinConvention::Adapted,
};
const REINITIALIZE_INSTANCE_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(&[INSTANCE_ARGUMENT], INITARGS_ARGUMENT),
    convention: ncl_object::BuiltinConvention::Adapted,
};
const UPDATE_INSTANCE_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(&[INSTANCE_ARGUMENT], INITARGS_ARGUMENT),
    convention: ncl_object::BuiltinConvention::Adapted,
};

/// A registration-ready initialization callback descriptor.
#[derive(Clone, Copy, Debug)]
pub struct BuiltinDescriptor {
    /// Package containing the function name.
    pub package: BuiltinPackage,
    /// External Lisp name.
    pub name: BuiltinName,
    /// Typed argument and calling convention metadata.
    pub builtin: Builtin,
    /// Rust callback used by `Runtime::register_builtin`.
    pub callback: ncl_object::RustBuiltin,
    /// Additional packages that expose this same implementation.
    pub aliases: &'static [BuiltinPackage],
}

/// Return the initialization callbacks owned by this module.
#[must_use]
pub const fn builtin_descriptors() -> &'static [BuiltinDescriptor] {
    &BUILTINS
}

const BUILTINS: [BuiltinDescriptor; 7] = [
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("CHANGE-CLASS"),
        builtin: CHANGE_CLASS_BUILTIN,
        callback: change_class_builtin,
        aliases: &[],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("UPDATE-INSTANCE-FOR-DIFFERENT-CLASS"),
        builtin: CHANGE_CLASS_BUILTIN,
        callback: update_for_different_class_builtin,
        aliases: &[],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("MAKE-INSTANCE"),
        builtin: MAKE_INSTANCE_BUILTIN,
        callback: make_instance_builtin,
        aliases: &[BuiltinPackage::NclMop],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("INITIALIZE-INSTANCE"),
        builtin: INITIALIZE_INSTANCE_BUILTIN,
        callback: initialize_instance_builtin,
        aliases: &[],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SHARED-INITIALIZE"),
        builtin: SHARED_INITIALIZE_BUILTIN,
        callback: shared_initialize_builtin,
        aliases: &[],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("REINITIALIZE-INSTANCE"),
        builtin: REINITIALIZE_INSTANCE_BUILTIN,
        callback: reinitialize_instance_builtin,
        aliases: &[],
    },
    BuiltinDescriptor {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("UPDATE-INSTANCE"),
        builtin: UPDATE_INSTANCE_BUILTIN,
        callback: update_instance_builtin,
        aliases: &[],
    },
];

#[derive(Clone, Copy)]
struct InitArgValue(Word);

#[derive(Clone, Copy)]
struct InitArg {
    key: Word,
    value: InitArgValue,
}

struct InitArgList {
    values: Vec<InitArg>,
}

impl InitArgList {
    fn new(words: &[Word]) -> Self {
        let (pairs, _) = words.as_chunks::<2>();
        let values = pairs
            .iter()
            .map(|&[key, value]| InitArg {
                key,
                value: InitArgValue(value),
            })
            .collect();
        Self { values }
    }

    /// The value of the leftmost argument that any of `keys` names.
    fn value_for_any(&self, keys: &[Word]) -> Option<InitArgValue> {
        self.values
            .iter()
            .find(|argument| keys.contains(&argument.key))
            .map(|argument| argument.value)
    }
}

/// The initialization arguments after the `leading` required ones.
///
/// CLHS 3.5.1.6: an odd number of them is a program error.
fn initarg_words<'args>(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'args>,
    leading: usize,
) -> Result<&'args [Word], ObjectError> {
    let words = args.as_slice().get(leading..).unwrap_or(&[]);
    if words.len().is_multiple_of(2) {
        return Ok(words);
    }
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
    Err(ObjectError::TypeError)
}

fn rooted_initargs<'scope>(
    scope: &mut Scope<'scope>,
    args: &BuiltinArgs<'_>,
    leading: usize,
) -> Result<HandleVec<'scope, Word>, ObjectError> {
    let locals = initarg_words(scope.context_mut(), args, leading)?
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<Local<'_, Word>>>();
    Ok(scope.root_many(&locals))
}

/// The arguments of a call: `leading`, and then `initargs`.
fn rooted_arguments<'scope>(
    scope: &mut Scope<'scope>,
    leading: &[Handle<'scope, Word>],
    initargs: &HandleVec<'scope, Word>,
) -> HandleVec<'scope, Word> {
    let locals = leading
        .iter()
        .chain(initargs.iter())
        .map(|handle| Local::from_word(scope.get(*handle).as_word()))
        .collect::<Vec<Local<'_, Word>>>();
    scope.root_many(&locals)
}

const fn type_error(ctx: &mut ThreadContext, datum: Word, expected: ObjectType) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    ObjectError::TypeError
}

fn instance_argument(ctx: &mut ThreadContext, word: Word) -> Result<Instance, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Instance(instance) => Ok(Instance::from_word(instance)),
        _ => Err(type_error(ctx, word, ObjectType::Instance)),
    }
}

/// The element `index` of `vector`, read under one heap lock, or `None` when
/// `vector` is not a simple vector that has it.
fn vector_element(ctx: &ThreadContext, vector: Word, index: usize) -> Option<Word> {
    // The words are the length and the elements up to this one.
    let words = ctx
        .read_object_words(vector, ncl_object::widetag::SIMPLE_VECTOR, 0..index + 2)
        .ok()?;
    let (length, elements) = words.split_first()?;
    let length = usize::try_from(length.as_fixnum()?).ok()?;
    elements.get(index).copied().filter(|_| index < length)
}

/// The simple vector of the slot descriptors of `class`, or `NIL`.
fn class_slot_vector(ctx: &ThreadContext, class: Word) -> Result<Word, ObjectError> {
    vector_element(ctx, class, CLASS_EFFECTIVE_SLOTS)
        .or_else(|| vector_element(ctx, class, CLASS_SLOTS))
        .ok_or(ObjectError::TypeError)
}

fn class_slots(ctx: &ThreadContext, class: Word) -> Result<Vec<Word>, ObjectError> {
    match class_slot_vector(ctx, class)? {
        Word::NIL => Ok(Vec::new()),
        slots => vector_words(ctx, slots),
    }
}

/// The words of a simple vector, read under one heap lock. They are not roots.
fn vector_words(ctx: &ThreadContext, vector: Word) -> Result<Vec<Word>, ObjectError> {
    let length = simple_vector_length(ctx, vector)?;
    ctx.read_object_words(vector, ncl_object::widetag::SIMPLE_VECTOR, 1..length + 1)
}

fn slot_name_words(ctx: &ThreadContext, mut slot_names: Word) -> Result<Vec<Word>, ObjectError> {
    let mut names = Vec::new();
    while slot_names != Word::NIL {
        if !slot_names.is_cons() {
            return Err(ObjectError::TypeError);
        }
        names.push(ncl_object::car(ctx, slot_names)?);
        slot_names = ncl_object::cdr(ctx, slot_names)?;
    }
    Ok(names)
}

fn resolve_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Word, ObjectError> {
    if matches!(classify_object(ctx, value), ObjectRef::SimpleVector(_)) {
        return Ok(value);
    }
    if matches!(classify_object(ctx, value), ObjectRef::Symbol(_)) {
        return ncl_clos::lookup_class_designator(ctx, runtime, value)?
            .ok_or(ObjectError::TypeError);
    }
    Err(type_error(ctx, value, ObjectType::SimpleVector))
}

fn make_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let supplied = rooted_initargs(&mut scope, args, 1)?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(args.required(0)?));
    let requested_class = scope.get(class).as_word();
    let named_class = matches!(
        classify_object(scope.context(), requested_class),
        ObjectRef::Symbol(_)
    );
    let class_word = resolve_class(scope.context_mut(), runtime, requested_class)?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(class_word));
    if named_class {
        let arguments = rooted_arguments(&mut scope, &[class], &supplied);
        return call_common_lisp(&mut scope, runtime, "MAKE-INSTANCE", &arguments, values);
    }
    if !ncl_clos::mop::class_is_instantiable(scope.context(), scope.get(class).as_word())? {
        return Err(ObjectError::TypeError);
    }
    let supplied_words = supplied
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let initargs = defaulted_initargs(&mut scope, runtime, class, &supplied_words, values)?;
    let class_word = scope.get(class).as_word();
    let standard = is_standard_class(scope.context(), class_word)?;
    let needs_validation = standard && !initargs.is_empty();
    let custom_allocation =
        needs_validation && ncl_clos::allocation_has_user_method(&mut scope, runtime, class)?;
    if needs_validation && !custom_allocation {
        check_new_instance_initargs(&mut scope, runtime, class, &initargs)?;
    }
    let instance = if standard {
        // CLHS 7.1: MAKE-INSTANCE calls ALLOCATE-INSTANCE, which users extend.
        let arguments = rooted_arguments(&mut scope, &[class], &initargs);
        let allocated =
            call_common_lisp(&mut scope, runtime, "ALLOCATE-INSTANCE", &arguments, values)?;
        values.clear();
        instance_argument(scope.context_mut(), allocated)?
    } else {
        let slot_count = class_slots(scope.context(), class_word)?.len();
        allocate_instance(
            scope.context_mut(),
            runtime,
            class_word,
            // Common Lisp instances start with unbound slots, not NIL values.
            // check-added-lines: allow(unbound) sentinel initialization
            &vec![Word::UNBOUND; slot_count], // check-added-lines: allow(unbound) sentinel initialization
        )?
    };
    let instance_handle: Handle<'_, Word> = scope.root(Local::from_word(instance.as_word()));
    values.clear();
    if custom_allocation {
        check_make_instance_initargs(&mut scope, runtime, class, instance_handle, &initargs)?;
    }
    let arguments = rooted_arguments(&mut scope, &[instance_handle], &initargs);
    call_common_lisp(
        &mut scope,
        runtime,
        "INITIALIZE-INSTANCE",
        &arguments,
        values,
    )?;
    values.clear();
    Ok(scope.get(instance_handle).as_word())
}

fn initialize_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance_handle: Handle<'_, Word> = scope.root(Local::from_word(args.required(0)?));
    let instance_word = scope.get(instance_handle).as_word();
    let initargs = rooted_initargs(&mut scope, args, 1)?;
    let _instance = instance_argument(scope.context_mut(), instance_word)?;
    let every_slot = scope.root(Local::from_word(Word::TRUE));
    let arguments = rooted_arguments(&mut scope, &[instance_handle, every_slot], &initargs);
    call_common_lisp(&mut scope, runtime, "SHARED-INITIALIZE", &arguments, values)?;
    values.clear();
    Ok(scope.get(instance_handle).as_word())
}

fn shared_initialize_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance_handle: Handle<'_, Word> = scope.root(Local::from_word(args.required(0)?));
    let instance_word = scope.get(instance_handle).as_word();
    let slot_names: Handle<'_, Word> = scope.root(Local::from_word(args.required(1)?));
    let initargs = rooted_initargs(&mut scope, args, 2)?;
    let instance = instance_argument(scope.context_mut(), instance_word)?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(ncl_object::instance_class(
        scope.context(),
        instance,
    )?));
    initialize_slots(
        &mut scope,
        runtime,
        instance_handle,
        class,
        slot_names,
        &initargs,
        values,
    )?;
    values.clear();
    Ok(scope.get(instance_handle).as_word())
}

/// Applies the default UPDATE-INSTANCE-FOR-REDEFINED-CLASS method.
///
/// # Errors
/// Returns an error for invalid arguments or a failed initialization call.
pub fn update_for_redefined_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance = scope.root(Local::from_word(args.required(0)?));
    let added = scope.root(Local::from_word(args.required(1)?));
    let discarded = scope.root(Local::from_word(args.required(2)?));
    let plist = scope.root(Local::from_word(args.required(3)?));
    let initargs = rooted_initargs(&mut scope, args, 4)?;
    let instance_word = scope.get(instance).as_word();
    let object = instance_argument(scope.context_mut(), instance_word)?;
    let class = ncl_object::instance_class(scope.context(), object)?;
    let class = scope.root(Local::from_word(class));
    let [instance_word, added_word, discarded_word, plist_word] =
        [instance, added, discarded, plist].map(|handle| scope.get(handle).as_word());
    let calls = [
        (
            "UPDATE-INSTANCE-FOR-REDEFINED-CLASS",
            vec![instance_word, added_word, discarded_word, plist_word],
        ),
        ("SHARED-INITIALIZE", vec![instance_word, added_word]),
    ];
    check_initargs(&mut scope, runtime, class, &initargs, calls)?;
    let arguments = rooted_arguments(&mut scope, &[instance, added], &initargs);
    call_common_lisp(&mut scope, runtime, "SHARED-INITIALIZE", &arguments, values)
}

include!("initialization_slot_store.rs");
include!("initialization_class_change.rs");
include!("initialization_slots.rs");
include!("initialization_reinitialization.rs");
include!("initialization_registration.rs");
