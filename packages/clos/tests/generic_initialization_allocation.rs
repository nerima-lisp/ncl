//! Allocation failures in initialization methods are reported and recoverable.

use ncl_object::{
    BuiltinArgs, FunctionObject, Handle, Instance, Local, MultipleValues, ObjectError, Runtime,
    Scope, StorageCondition, ThreadContext, Word,
};

const LIMIT: usize = 1024;
const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);

fn call<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: Handle<'ctx>,
    args: &[Word],
    count: usize,
) -> Result<Word, ObjectError> {
    let implementation = runtime
        .builtin_implementation(
            scope.context(),
            FunctionObject::try_from(scope.get(function).as_word())?,
        )
        .ok_or(ObjectError::Layout)?;
    scope
        .context_mut()
        .thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = (implementation.function)(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(args),
        &mut MultipleValues::new(),
    );
    scope
        .context_mut()
        .thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    result
}

fn builtin<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
) -> Result<Handle<'ctx>, ObjectError> {
    let function = runtime
        .function(scope.context_mut(), "NCL-MOP", name)
        .ok_or(ObjectError::Layout)?;
    FunctionObject::try_from(function)?;
    Ok(scope.root(Local::from_word(function)))
}

fn standard_class<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<Handle<'ctx>, ObjectError> {
    let parent = runtime
        .class(scope.context_mut(), "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let parent = scope.root::<Word>(Local::from_word(parent));
    let parents = scope.root_many(&[Local::from_word(scope.get(parent).as_word())]);
    let parents = scope.make_list(runtime, &parents)?;
    let parents_word = scope.get(parents).as_word();
    let nil = Word::NIL;
    let class = ncl_clos::make_class(scope.context_mut(), runtime, nil, parents_word, nil, nil)?;
    let class = scope.root::<Word>(Local::from_word(class));
    let precedence =
        ncl_clos::mop::class_precedence_order(scope.context(), scope.get(class).as_word())?;
    assert!(precedence.contains(&scope.get(parent).as_word()));
    Ok(class)
}

#[test]
fn change_class_fixture_succeeds_without_injected_failures() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let old = standard_class(&mut scope, &runtime)?;
    let new = standard_class(&mut scope, &runtime)?;
    let old_word = scope.get(old).as_word();
    let instance =
        ncl_clos::make_instance(scope.context_mut(), &runtime, old_word, &[]).map_err(|error| {
            eprintln!("baseline instance setup: {error:?}");
            error
        })?;
    let instance = scope.root::<Word>(Local::from_word(instance));
    let function = builtin(&mut scope, &runtime, "%CHANGE-CLASS-DEFAULT")?;
    let args = [instance, new].map(|value| scope.get(value).as_word());
    call(&mut scope, &runtime, function, &args, usize::MAX).map_err(|error| {
        eprintln!("baseline CHANGE-CLASS: {error:?}");
        error
    })?;
    let actual = ncl_object::instance_class(
        scope.context(),
        Instance::from_word(scope.get(instance).as_word()),
    )?;
    assert_eq!(actual, scope.get(new).as_word());
    Ok(())
}

#[test]
fn change_class_reports_each_failed_allocation_and_recovers() -> Result<(), ObjectError> {
    for count in 0..LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        let old = standard_class(&mut scope, &runtime)?;
        let new = standard_class(&mut scope, &runtime)?;
        let old_word = scope.get(old).as_word();
        let instance = ncl_clos::make_instance(scope.context_mut(), &runtime, old_word, &[])?;
        let instance: Handle<'_, Word> = scope.root(Local::from_word(instance));
        let function = builtin(&mut scope, &runtime, "%CHANGE-CLASS-DEFAULT")?;
        let args = [instance, new].map(|value| scope.get(value).as_word());
        match call(&mut scope, &runtime, function, &args, count) {
            Ok(_) => {
                assert!(count > 0);
                let actual = ncl_object::instance_class(
                    scope.context(),
                    Instance::from_word(scope.get(instance).as_word()),
                )?;
                assert_eq!(actual, scope.get(new).as_word());
                return Ok(());
            }
            Err(error) => {
                assert_eq!(error, EXHAUSTED, "allocation {count}");
                let old_word = scope.get(old).as_word();
                let retry = ncl_clos::make_instance(scope.context_mut(), &runtime, old_word, &[])?;
                let retry = scope.root::<Word>(Local::from_word(retry));
                let args = [retry, new].map(|value| scope.get(value).as_word());
                call(&mut scope, &runtime, function, &args, usize::MAX).map_err(|error| {
                    eprintln!("retry after allocation {count}: {error:?}");
                    error
                })?;
                let actual = ncl_object::instance_class(
                    scope.context(),
                    Instance::from_word(scope.get(retry).as_word()),
                )?;
                assert_eq!(actual, scope.get(new).as_word());
            }
        }
    }
    panic!("CHANGE-CLASS did not succeed within {LIMIT} allocations");
}

#[test]
fn make_instances_obsolete_reports_each_failed_allocation_and_recovers() -> Result<(), ObjectError>
{
    for count in 0..LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        let name = scope.intern(&runtime, "COMMON-LISP", "STANDARD-OBJECT")?;
        let class = runtime
            .class(scope.context_mut(), "STANDARD-OBJECT")
            .ok_or(ObjectError::Layout)?;
        let class = scope.root::<Word>(Local::from_word(class));
        let function = builtin(&mut scope, &runtime, "%MAKE-INSTANCES-OBSOLETE-DEFAULT")?;
        let argument = scope.get(name).as_word();
        match call(&mut scope, &runtime, function, &[argument], count) {
            Ok(result) => {
                assert!(count > 0);
                assert_eq!(result, scope.get(class).as_word());
                return Ok(());
            }
            Err(error) => {
                assert_eq!(error, EXHAUSTED, "allocation {count}");
                let argument = scope.get(name).as_word();
                let result = call(&mut scope, &runtime, function, &[argument], usize::MAX)?;
                assert_eq!(result, scope.get(class).as_word());
            }
        }
    }
    panic!("MAKE-INSTANCES-OBSOLETE did not succeed within {LIMIT} allocations");
}
