use super::*;

#[path = "coverage_capacity_more_tests.rs"]
mod coverage_capacity_more_tests;

#[path = "dispatch_region_tests.rs"]
mod dispatch_region_tests;

#[path = "dispatch_error_tests.rs"]
mod dispatch_error_tests;

#[path = "dispatch_specializer_mismatch_tests.rs"]
mod dispatch_specializer_mismatch_tests;

#[path = "dispatch_descriptor_tests.rs"]
mod dispatch_descriptor_tests;

#[path = "dispatch_malformed_plist_tests.rs"]
mod dispatch_malformed_plist_tests;

#[path = "dispatch_capacity_tests.rs"]
mod dispatch_capacity_tests;

#[path = "dispatch_initialization_capacity_tests.rs"]
mod dispatch_initialization_capacity_tests;

#[path = "generic_capacity_tests.rs"]
mod generic_capacity_tests;

#[path = "long_arguments_capacity_tests.rs"]
mod long_arguments_capacity_tests;

#[path = "long_groups_capacity_tests.rs"]
mod long_groups_capacity_tests;

#[path = "method_combination_package_lock_tests.rs"]
mod method_combination_package_lock_tests;

const FULL: ObjectError = ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded);

/// Bounds a sweep, far above the allocations of one attempt.
const ALLOCATION_LIMIT: usize = 65_536;

/// Root fillers until neither an object with a header nor a cons fits.
fn fill_heap(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    roots: &mut [Word],
) -> Result<usize, ObjectError> {
    let mut filled = 0;
    loop {
        let before = filled;
        for size in [
            Some(65_536),
            Some(4_096),
            Some(256),
            Some(16),
            Some(1),
            None,
        ] {
            loop {
                let made = match size {
                    Some(words) => ncl_object::allocate(ctx, runtime, 0x7f, words),
                    None => ncl_object::make_cons(ctx, runtime, Word::NIL, Word::NIL),
                };
                match made {
                    Ok(value) => {
                        *roots.get_mut(filled).ok_or(ObjectError::Layout)? = value;
                        filled += 1;
                    }
                    Err(error) if error == FULL => break,
                    Err(error) => return Err(error),
                }
            }
        }
        if filled == before {
            return Ok(filled);
        }
    }
}

/// Require a failure on a full heap, then a success once enough of it is released.
fn check_capacity_recovery(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    inputs: &[Word],
    mut attempt: impl FnMut(&mut ThreadContext, &[Word]) -> Result<bool, ObjectError>,
) -> Result<(), ObjectError> {
    let mut initial = inputs.to_vec();
    initial.resize(inputs.len() + 16_384, Word::NIL);
    ncl_object::with_rooted_slice(ctx, &initial, |ctx, roots| {
        let mut recovered = |ctx: &mut ThreadContext, roots: &[Word]| match attempt(
            ctx,
            roots.get(..inputs.len()).ok_or(ObjectError::Layout)?,
        ) {
            Err(error) if error == FULL => Ok(false),
            result => result,
        };
        let fillers = roots.get_mut(inputs.len()..).ok_or(ObjectError::Layout)?;
        let filled = fill_heap(ctx, runtime, fillers)?;
        assert!(!recovered(ctx, roots)?, "a full heap reports no failure");
        for position in (inputs.len()..inputs.len() + filled).rev() {
            *roots.get_mut(position).ok_or(ObjectError::Layout)? = Word::NIL;
            ctx.collect(true)?;
            if recovered(ctx, roots)? {
                return Ok(());
            }
        }
        Err(ObjectError::Layout)
    })
}

/// Fail every allocation of an attempt in turn, then check a full heap.
fn check_recovery_from_each_allocation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    inputs: &[Word],
    mut attempt: impl FnMut(&mut ThreadContext, &[Word]) -> Result<bool, ObjectError>,
) -> Result<(), ObjectError> {
    let inputs = ncl_object::with_rooted_slice(ctx, inputs, |ctx, inputs| {
        for failures in 0..ALLOCATION_LIMIT {
            ctx.thread_access()
                .set_fail_allocation_after_for_test(failures)?;
            let result = attempt(ctx, inputs);
            let probe = if matches!(result, Ok(true)) {
                Some(ncl_object::allocate(ctx, runtime, 0x7f, 1))
            } else {
                None
            };
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Ok(true) => {
                    assert!(failures > 0, "the attempt allocates nothing");
                    assert!(matches!(probe, Some(Err(error)) if error == FULL));
                    return Ok(inputs.to_vec());
                }
                Ok(false) => panic!("allocation failure returned an unexpected value"),
                Err(error) if error == FULL => {}
                Err(error) => return Err(error),
            }
        }
        Err(ObjectError::Layout)
    })?;
    check_capacity_recovery(ctx, runtime, &inputs, attempt)
}

#[test]
fn an_unfinished_generic_definition_leaves_the_name_undefined() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let parameter = scope.intern(&runtime, "NCL", "X")?;
    let define = scope.intern(&runtime, COMMON_LISP, "%CLOS-DEFINE-GENERIC")?;
    let function = ncl_object::symbol_function(scope.context(), scope.get(define).as_word())?;
    let function = scope.root(Local::from_word(function));
    let parameters = [scope.get(parameter).as_word()];
    let lambda_list = list(&mut scope, &runtime, &parameters)?;
    // One definition can fit in the space the fill leaves over. Each new name
    // grows its property list, so this many cannot all fit.
    let names = (0..512)
        .map(|index| scope.intern(&runtime, "NCL", &format!("CAPACITY-GENERIC-{index}")))
        .collect::<Result<Vec<_>, _>>()?;
    let input = [function, lambda_list]
        .into_iter()
        .map(|handle| scope.get(handle).as_word())
        .chain(names.iter().map(|name| scope.get(*name).as_word()))
        .collect::<Vec<_>>();
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let mut scope = Scope::new(ctx);
        let roots = input
            .iter()
            .map(|word| scope.root(Local::from_word(*word)))
            .collect::<Vec<ncl_object::Handle<'_>>>();
        let [function, lambda_list, names @ ..] = roots.as_slice() else {
            return Err(ObjectError::Layout);
        };
        for name in names {
            let name_word = scope.get(*name).as_word();
            let function_word = scope.get(*function).as_word();
            scope.context_mut().write_object_slot(
                name_word,
                ncl_object::symbol_offset::FUNCTION,
                function_word,
            )?;
            let arguments = [name_word, scope.get(*lambda_list).as_word()];
            let defined = clos_define_generic_builtin(
                scope.context_mut(),
                &runtime,
                &BuiltinArgs::new(&arguments),
                &mut MultipleValues::new(),
            );
            let name_word = scope.get(*name).as_word();
            let function_word = ncl_object::symbol_function(scope.context(), name_word)?;
            assert_eq!(function_word.is_unbound(), defined.is_err());
            defined?;
        }
        Ok(true)
    })
}

#[test]
fn method_combination_expansion_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(&runtime, "NCL", "CAPACITY-COMBINATION")?;
    let mut words = vec![
        scope.get(define).as_word(),
        scope.get(name).as_word(),
        Word::NIL,
        Word::NIL,
    ];
    words.resize(2052, Word::fixnum(7));
    let form = list(&mut scope, &runtime, &words)?;
    let input = [scope.get(form).as_word()];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let expansion = define_method_combination_macro_builtin(
            ctx,
            &runtime,
            &BuiltinArgs::new(input),
            &mut MultipleValues::new(),
        )?;
        assert!(expansion.is_cons());
        Ok(true)
    })
}

#[test]
fn shared_initialization_registration_recovers_after_capacity_exhaustion() -> Result<(), ObjectError>
{
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    check_capacity_recovery(&mut ctx, &runtime, &[], |ctx, _| {
        let value = {
            let mut scope = Scope::new(ctx);
            let name = scope.intern(&runtime, COMMON_LISP, "SHARED-INITIALIZE")?;
            lib_method_combination_registration::initialize_generic_function_with_specializers(
                &mut scope,
                &runtime,
                name,
                &["%INSTANCE", "%SLOTS"],
                &[(&["STANDARD-OBJECT", "T"], "%SHARED-INITIALIZE-DEFAULT")],
            )?;
            let registry = method_registry(&mut scope, &runtime, name)?;
            scope.get(registry).as_word()
        };
        assert_eq!(form_elements(ctx, value)?.len(), 1);
        Ok(true)
    })
}

#[test]
fn generic_method_forms_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "CAPACITY-GENERIC")?;
    let method = scope.intern(&runtime, "KEYWORD", "METHOD")?;
    let fields = [scope.get(method).as_word(), Word::NIL, Word::fixnum(7)];
    let option = list(&mut scope, &runtime, &fields)?;
    assert!(defgeneric_method_forms(&mut scope, &runtime, name, &[option])?.is_some());
    let inputs = [scope.get(name).as_word(), scope.get(option).as_word()];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &inputs, |ctx, input| {
        let mut scope = Scope::new(ctx);
        let name = scope.root(Local::from_word(*input.first().ok_or(ObjectError::Layout)?));
        let option = scope.root(Local::from_word(*input.get(1).ok_or(ObjectError::Layout)?));
        Ok(defgeneric_method_forms(&mut scope, &runtime, name, &[option])?.is_some())
    })
}
