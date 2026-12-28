//! Custom effective-method compilation reports allocation failure and can be retried.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, Handle, LambdaList, Local, MultipleValues, ObjectError,
    Parameter, ParameterType, Runtime, Scope, StorageCondition, ThreadContext, Word,
};

const LIMIT: usize = 1024;
const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
const PARAMETER: Parameter = Parameter {
    name: BuiltinName::new("ARG"),
    ty: ParameterType::Any,
};
static FAIL_AT: AtomicUsize = AtomicUsize::new(usize::MAX);
static BUILDER_ENTERED: AtomicBool = AtomicBool::new(false);

fn builder(
    ctx: &mut ThreadContext,
    _: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    BUILDER_ENTERED.store(true, Ordering::SeqCst);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(FAIL_AT.load(Ordering::SeqCst))?;
    Ok(Word::NIL)
}

fn eval(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    runtime
        .function(ctx, "NCL-TEST", "R2-EFFECTIVE")
        .ok_or(ObjectError::Layout)
}

fn effective(
    _: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.get(0).ok_or(ObjectError::Layout)?;
    Ok(Word::fixnum(17))
}

fn register(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: BuiltinPackage,
    name: &'static str,
    arity: &'static [Parameter],
    function: ncl_object::RustBuiltin,
) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(arity),
        convention: BuiltinConvention::Adapted,
    };
    let implementation = BuiltinImplementation::adapted(descriptor, function, |args| {
        Ok((0..args.len())
            .filter_map(|index| args.get(index))
            .collect())
    });
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(package, BuiltinName::new(name)),
        implementation,
    )?;
    Ok(())
}

fn list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    values: &[Handle<'ctx>],
) -> Result<Handle<'ctx>, ObjectError> {
    let values = values
        .iter()
        .map(|value| Local::from_word(scope.get(*value).as_word()))
        .collect::<Vec<_>>();
    let values = scope.root_many(&values);
    scope.make_list(runtime, &values)
}

fn property<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: Handle<'ctx>,
    key: Handle<'ctx>,
    value: Handle<'ctx>,
) -> Result<(), ObjectError> {
    let old = ncl_object::symbol_plist(scope.context(), scope.get(name).as_word())?;
    let old = scope.root::<Word>(Local::from_word(old));
    let tail = scope.make_cons(runtime, value, old)?;
    let plist = scope.make_cons(runtime, key, tail)?;
    let [name, plist] = [name, plist].map(|value| scope.get(value).as_word());
    ncl_object::set_symbol_plist(scope.context_mut(), name, plist)
}

fn dispatch<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: Handle<'ctx>,
    generic: Handle<'ctx>,
    arguments: Handle<'ctx>,
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(scope.get(function).as_word())?;
    let implementation = runtime
        .builtin_implementation(scope.context(), function)
        .ok_or(ObjectError::Layout)?;
    let args = [generic, arguments].map(|value| scope.get(value).as_word());
    (implementation.function)(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&args),
        &mut MultipleValues::new(),
    )
}

fn exercise(count: usize) -> Result<bool, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    register(
        &runtime,
        &mut ctx,
        BuiltinPackage::NclTest,
        "R2-BUILDER",
        &[PARAMETER; 6],
        builder,
    )?;
    register(
        &runtime,
        &mut ctx,
        BuiltinPackage::NclTest,
        "R2-EFFECTIVE",
        &[PARAMETER],
        effective,
    )?;
    register(
        &runtime,
        &mut ctx,
        BuiltinPackage::CommonLisp,
        "EVAL",
        &[PARAMETER],
        eval,
    )?;
    let mut scope = Scope::new(&mut ctx);
    let generic = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
    let combination = scope.intern(&runtime, "NCL-TEST", "R2-COMBINATION")?;
    let builder = scope.intern(&runtime, "NCL-TEST", "R2-BUILDER")?;
    let generic_key = scope.intern(&runtime, "NCL", "%CLOS-METHOD-COMBINATION")?;
    let function_key = scope.intern(&runtime, "NCL", "%CLOS-METHOD-COMBINATION-FUNCTION")?;
    let definition_key = scope.intern(&runtime, "NCL", "%CLOS-METHOD-COMBINATION-DEFINITION")?;
    let order = scope.intern(&runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let methods = scope.intern(&runtime, "NCL-TEST", "METHODS")?;
    let wildcard = scope.intern(&runtime, "COMMON-LISP", "*")?;
    let nil = scope.root::<Word>(Local::from_word(Word::NIL));
    let group = list(&mut scope, &runtime, &[methods, wildcard])?;
    let groups = list(&mut scope, &runtime, &[group])?;
    let definition = list(&mut scope, &runtime, &[nil, combination, nil, groups])?;
    let encoded = list(&mut scope, &runtime, &[combination, order, nil])?;
    property(&mut scope, &runtime, combination, function_key, builder)?;
    property(
        &mut scope,
        &runtime,
        combination,
        definition_key,
        definition,
    )?;
    property(&mut scope, &runtime, generic, generic_key, encoded)?;
    let class = runtime
        .class(scope.context_mut(), "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let class = scope.root::<Word>(Local::from_word(class));
    let arguments = list(&mut scope, &runtime, &[class])?;
    let dispatch_function = runtime
        .function(scope.context_mut(), "COMMON-LISP", "%CLOS-DISPATCH")
        .ok_or(ObjectError::Layout)?;
    let dispatch_function = scope.root::<Word>(Local::from_word(dispatch_function));
    BUILDER_ENTERED.store(false, Ordering::SeqCst);
    FAIL_AT.store(count, Ordering::SeqCst);
    let result = dispatch(&mut scope, &runtime, dispatch_function, generic, arguments);
    scope
        .context_mut()
        .thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert!(BUILDER_ENTERED.load(Ordering::SeqCst));
    match result {
        Ok(value) => {
            assert_eq!(value, Word::fixnum(17));
            Ok(true)
        }
        Err(error) => {
            assert_eq!(error, EXHAUSTED, "allocation {count}");
            FAIL_AT.store(usize::MAX, Ordering::SeqCst);
            let value = dispatch(&mut scope, &runtime, dispatch_function, generic, arguments)?;
            assert_eq!(value, Word::fixnum(17));
            Ok(false)
        }
    }
}

#[test]
fn custom_combination_compilation_reports_allocation_failures_and_recovers()
-> Result<(), ObjectError> {
    assert!(exercise(usize::MAX)?);
    for count in 0..LIMIT {
        if exercise(count)? {
            assert!(count > 0);
            return Ok(());
        }
    }
    panic!("custom combination did not compile within {LIMIT} allocations");
}
