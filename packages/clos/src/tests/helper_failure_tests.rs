//! The helpers behind method definition report a failed allocation wherever it
//! happens, and work once memory is available again.

use super::definition_failure_tests::{ALLOCATION_LIMIT, EXHAUSTED};
use super::*;
use ncl_object::Handle;

/// Fail each allocation of `attempt` on a new symbol in turn, in a runtime
/// that has interned none of the names it needs.
fn sweep(
    attempt: impl for<'ctx> Fn(&mut Scope<'ctx>, &Runtime, Handle<'ctx>) -> Result<(), ObjectError>,
) -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let mut scope = Scope::new(&mut ctx);
        let name = scope.intern(&runtime, "NCL", "AREA")?;
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = attempt(&mut scope, &runtime, name);
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result.is_ok() {
            assert!(count > 0);
            return Ok(());
        }
        assert_eq!(result, Err(EXHAUSTED), "after {count} allocations");
        attempt(&mut scope, &runtime, name)?;
    }
    Err(EXHAUSTED)
}

#[test]
fn setf_writers_report_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(|scope, runtime, _name| register_setf_writers(scope.context_mut(), runtime))
}

#[test]
fn a_method_registry_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(|scope, runtime, name| {
        let registry = method_registry(scope, runtime, name)?;
        assert_eq!(scope.get(registry).as_word(), Word::NIL);
        Ok(())
    })?;
    sweep(|scope, runtime, name| {
        assert!(!has_method_registry(scope, runtime, name)?);
        Ok(())
    })?;
    sweep(|scope, runtime, name| {
        let registry = scope.root(Local::from_word(Word::fixnum(1)));
        set_method_registry(scope, runtime, name, registry)?;
        let stored = method_registry(scope, runtime, name)?;
        assert_eq!(scope.get(stored).as_word(), Word::fixnum(1));
        Ok(())
    })
}

/// CLHS DEFGENERIC: the default method combination is STANDARD.
#[test]
fn the_default_combination_reports_each_failed_allocation() -> Result<(), ObjectError> {
    sweep(|scope, runtime, name| {
        let (combination, _, options) = generic_method_combination(scope, runtime, name)?;
        let combination = scope.get(combination).as_word();
        assert_eq!(
            symbol_name_string(scope.context(), combination)?,
            "STANDARD"
        );
        assert_eq!(scope.get(options).as_word(), Word::NIL);
        Ok(())
    })
}

#[test]
fn a_method_definition_that_is_not_a_list_is_an_error() -> Result<(), ObjectError> {
    sweep(|scope, runtime, _name| {
        let specializers = scope.root(Local::from_word(Word::NIL));
        method_definition_parts(scope, runtime, specializers).map(|_| ())?;
        let number = scope.root(Local::from_word(Word::fixnum(1)));
        assert!(method_definition_parts(scope, runtime, number).is_err());
        Ok(())
    })
}
