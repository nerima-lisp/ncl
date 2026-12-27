use super::*;

#[test]
fn initialization_dispatch_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let class = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    let function = runtime
        .function(&mut ctx, COMMON_LISP, "MAKE-INSTANCE")
        .ok_or(ObjectError::Layout)?;
    let input = [class, function];
    let mut failures = 0;
    let mut recovered = false;
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let class = *input.first().ok_or(ObjectError::Layout)?;
        let function = *input.get(1).ok_or(ObjectError::Layout)?;
        ncl_object::with_rooted_slice(ctx, &[class, function, Word::NIL], |ctx, roots| {
            let was_recovered = recovered;
            let [class, function, chain] = roots else {
                return Err(ObjectError::Layout);
            };
            let capacity = fill_with_conses(ctx, &runtime, chain, usize::MAX)?;
            let rooms = std::iter::successors(Some(1_usize), |room| room.checked_mul(2))
                .take_while(|room| *room < capacity);
            for room in std::iter::once(0).chain(rooms).chain([capacity]) {
                *chain = Word::NIL;
                ctx.collect(true)?;
                fill_with_conses(ctx, &runtime, chain, capacity - room)?;
                match make_instance_generic(
                    ctx,
                    &runtime,
                    &BuiltinArgs::new(&[*class]),
                    &mut MultipleValues::new(),
                ) {
                    Ok(object) => {
                        assert_eq!(instance_class(ctx, Instance::from_word(object))?, *class);
                        let actual = runtime
                            .function(ctx, COMMON_LISP, "MAKE-INSTANCE")
                            .ok_or(ObjectError::Layout)?;
                        assert_eq!(actual, *function);
                        recovered = true;
                        return Ok(was_recovered);
                    }
                    Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                        failures += 1;
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(false)
        })
    })?;
    assert!(failures > 0);
    Ok(())
}

/// Root conses until `count` exist or the heap is full, and return their number.
fn fill_with_conses(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    chain: &mut Word,
    count: usize,
) -> Result<usize, ObjectError> {
    for made in 0..count {
        match ncl_object::make_cons(ctx, runtime, Word::NIL, *chain) {
            Ok(cell) => *chain = cell,
            Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                return Ok(made);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(count)
}

#[test]
fn initialization_registration_recovers_from_each_failed_allocation() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut failures = 0;
    let mut recovered = false;
    // Each call leaves room for more conses than the last, so that the call
    // fails before, between and after its conses however much one step frees. The
    // recovery is reported one step late: the helper expects a failure first.
    check_capacity_recovery(&mut ctx, &runtime, &[], |ctx, _| {
        ncl_object::with_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
            let [chain] = roots else {
                return Err(ObjectError::Layout);
            };
            let was_recovered = recovered;
            let capacity = fill_with_conses(ctx, &runtime, chain, usize::MAX)?;
            let rooms = std::iter::successors(Some(1_usize), |room| room.checked_mul(2))
                .take_while(|room| *room < capacity);
            for room in std::iter::once(0).chain(rooms).chain([capacity]) {
                *chain = Word::NIL;
                ctx.collect(true)?;
                fill_with_conses(ctx, &runtime, chain, capacity - room)?;
                let result = (|| {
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
                    Ok::<_, ObjectError>(scope.get(registry).as_word())
                })();
                match result {
                    Ok(registry) => {
                        let [entry] = form_elements(ctx, registry)?[..] else {
                            return Err(ObjectError::Layout);
                        };
                        let fields = form_elements(ctx, entry)?;
                        let specializers = *fields.first().ok_or(ObjectError::Layout)?;
                        assert_eq!(form_elements(ctx, specializers)?.len(), 2);
                        recovered = true;
                        break;
                    }
                    Err(error) => assert_eq!(
                        error,
                        ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)
                    ),
                }
                failures += 1;
            }
            Ok(was_recovered)
        })
    })?;
    assert!(failures > 1);
    Ok(())
}

#[test]
fn a_class_definition_recovers_from_heap_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "CAPACITY-CLASS")?;
    let mut words = Vec::new();
    let symbols = [
        ("NCL", "SHARED"),
        ("KEYWORD", "INITARG"),
        ("KEYWORD", "A"),
        ("KEYWORD", "INITARG"),
        ("KEYWORD", "B"),
        ("KEYWORD", "ALLOCATION"),
        ("KEYWORD", "CLASS"),
    ];
    for (package, symbol) in symbols {
        let symbol = scope.intern(&runtime, package, symbol)?;
        words.push(scope.get(symbol).as_word());
    }
    let slot = list(&mut scope, &runtime, &words)?;
    let slot = scope.get(slot).as_word();
    let slots = list(&mut scope, &runtime, &[slot])?;
    let inputs = [
        scope.get(name).as_word(),
        Word::NIL,
        scope.get(slots).as_word(),
    ];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &inputs, |ctx, input| {
        let arguments = BuiltinArgs::new(input);
        define_class_builtin(ctx, &runtime, &arguments, &mut MultipleValues::new())?;
        Ok(true)
    })?;
    let class = runtime
        .class(&mut ctx, "CAPACITY-CLASS")
        .ok_or(ObjectError::Layout)?;
    let slots = simple_vector_ref(&ctx, class, CLASS_SLOTS)?;
    let slot = simple_vector_ref(&ctx, slots, 0)?;
    let initargs = simple_vector_ref(&ctx, slot, 1)?;
    assert_eq!(form_elements(&ctx, initargs)?.len(), 2);
    Ok(())
}
