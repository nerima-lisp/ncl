use super::*;

#[test]
fn method_combination_propagates_locked_package_errors() -> Result<(), ObjectError> {
    for (package_name, is_long) in [("KEYWORD", true), (COMMON_LISP, true), (COMMON_LISP, false)] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
        let name = scope.intern(&runtime, "NCL", "LOCKED-COMBINATION")?;
        let mut words = vec![scope.get(define).as_word(), scope.get(name).as_word()];
        if is_long {
            words.extend([Word::NIL, Word::NIL]);
        }
        let form = list(&mut scope, &runtime, &words)?;
        let form_word = scope.get(form).as_word();
        let package_word = runtime
            .find_package(scope.context(), package_name)
            .ok_or(ObjectError::Layout)?;
        ncl_object::Package::from_word(package_word).set_locked(scope.context_mut(), true)?;
        let result = define_method_combination_macro_builtin(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&[form_word]),
            &mut MultipleValues::new(),
        );
        assert!(matches!(result, Err(ObjectError::TypeError)));
        assert!(matches!(
            scope.context_mut().take_pending_lisp_error(),
            Some(ncl_object::LispError::PackageError(
                ncl_object::PackageError::Locked
            ))
        ));
    }
    Ok(())
}
