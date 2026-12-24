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
    let name = scope.intern(&runtime, "NCL", "CAPACITY-GENERIC")?;
    let parameter = scope.intern(&runtime, "NCL", "X")?;
    let define = scope.intern(&runtime, COMMON_LISP, "%CLOS-DEFINE-GENERIC")?;
    let function = ncl_object::symbol_function(scope.context(), scope.get(define).as_word())?;
    let parameters = [scope.get(parameter).as_word()];
    let lambda_list = list(&mut scope, &runtime, &parameters)?;
    let input = [
        scope.get(name).as_word(),
        scope.get(lambda_list).as_word(),
        function,
    ];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let &[mut name, lambda_list, function] = input else {
            return Err(ObjectError::Layout);
        };
        ctx.write_object_slot(name, ncl_object::symbol_offset::FUNCTION, function)?;
        ncl_object::with_root(ctx, &mut name, |ctx, name| {
            let arguments = [name.get(), lambda_list];
            let defined = clos_define_generic_builtin(
                ctx,
                &runtime,
                &BuiltinArgs::new(&arguments),
                &mut MultipleValues::new(),
            );
            if let Err(error) = defined {
                assert!(ncl_object::symbol_function(ctx, name.get())?.is_unbound());
                return Err(error);
            }
            assert!(!ncl_object::symbol_function(ctx, name.get())?.is_unbound());
            Ok(true)
        })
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
