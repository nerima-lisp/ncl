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

fn check_capacity_recovery(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    inputs: &[Word],
    mut attempt: impl FnMut(&mut ThreadContext, &[Word]) -> Result<bool, ObjectError>,
) -> Result<(), ObjectError> {
    let mut initial = vec![Word::NIL; 1024];
    initial
        .get_mut(..inputs.len())
        .ok_or(ObjectError::Layout)?
        .copy_from_slice(inputs);
    ncl_object::with_rooted_slice(ctx, &initial, |ctx, roots| {
        let mut next = inputs.len();
        for size in [65_536, 4_096, 256, 16, 1] {
            loop {
                match ncl_object::allocate(ctx, runtime, 0x7f, size) {
                    Ok(value) => {
                        *roots.get_mut(next).ok_or(ObjectError::Layout)? = value;
                        next += 1;
                    }
                    Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        let mut exhausted = false;
        for position in (inputs.len()..next).rev() {
            *roots.get_mut(position).ok_or(ObjectError::Layout)? = Word::NIL;
            ctx.collect(true)?;
            let input = roots.get(..inputs.len()).ok_or(ObjectError::Layout)?;
            match attempt(ctx, input) {
                Ok(true) => {
                    assert!(exhausted);
                    return Ok(());
                }
                Ok(false)
                | Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    exhausted = true;
                }
                Err(error) => return Err(error),
            }
        }
        Err(ObjectError::Layout)
    })
}

#[test]
fn an_unfinished_generic_definition_leaves_the_name_undefined() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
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
fn method_expansion_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let mut symbol = |package: &str, name: &str| scope.intern(&runtime, package, name);
    let defmethod = symbol(COMMON_LISP, "DEFMETHOD")?;
    let name = symbol("NCL", "CAPACITY-METHOD")?;
    let value = symbol("NCL", "VALUE")?;
    let integer = symbol(COMMON_LISP, "INTEGER")?;
    let key = symbol(COMMON_LISP, "&KEY")?;
    let option = symbol("NCL", "OPTION")?;
    let lambda = symbol(COMMON_LISP, "LAMBDA")?;
    let function = symbol(COMMON_LISP, "FUNCTION")?;
    let next = symbol(COMMON_LISP, "CALL-NEXT-METHOD")?;
    let next_p = symbol(COMMON_LISP, "NEXT-METHOD-P")?;
    let words = [scope.get(value).as_word(), scope.get(integer).as_word()];
    let specializer = list(&mut scope, &runtime, &words)?;
    let words = [specializer, key, option].map(|handle| scope.get(handle).as_word());
    let lambda_list = list(&mut scope, &runtime, &words)?;
    let words = [scope.get(next).as_word(), scope.get(value).as_word()];
    let call = list(&mut scope, &runtime, &words)?;
    let words = [scope.get(value).as_word()];
    let parameters = list(&mut scope, &runtime, &words)?;
    let words = [lambda, parameters, call].map(|handle| scope.get(handle).as_word());
    let closure = list(&mut scope, &runtime, &words)?;
    let words = [function, next].map(|handle| scope.get(handle).as_word());
    let next_function = list(&mut scope, &runtime, &words)?;
    let words = [function, next_p].map(|handle| scope.get(handle).as_word());
    let next_p_function = list(&mut scope, &runtime, &words)?;
    let words = [
        defmethod,
        name,
        lambda_list,
        closure,
        next_function,
        next_p_function,
        call,
    ]
    .map(|handle| scope.get(handle).as_word());
    let form = list(&mut scope, &runtime, &words)?;
    let input = [scope.get(form).as_word()];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let expansion = defmethod_macro_builtin(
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
fn method_combination_expansion_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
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
fn shared_initialization_specializers_recover_after_capacity_exhaustion() -> Result<(), ObjectError>
{
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    check_capacity_recovery(&mut ctx, &runtime, &[], |ctx, _| {
        let value = {
            let mut scope = Scope::new(ctx);
            let specializers = initialization_specializers(&mut scope, &runtime, 2)?;
            scope.get(specializers).as_word()
        };
        assert_eq!(form_elements(ctx, value)?.len(), 2);
        Ok(true)
    })
}

#[test]
fn generic_method_forms_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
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
