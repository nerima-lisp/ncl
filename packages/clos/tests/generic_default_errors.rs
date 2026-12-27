//! Invalid arguments to the default generic-function methods.

use ncl_object::{
    BuiltinArgs, FunctionObject, Handle, LispError, Local, MultipleValues, ObjectError,
    ProgramError, Runtime, Scope, ThreadContext, Word,
};

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "NCL-MOP", name)
        .ok_or(ObjectError::Layout)?;
    let implementation = runtime
        .builtin_implementation(ctx, FunctionObject::try_from(function)?)
        .ok_or(ObjectError::Layout)?;
    (implementation.function)(
        ctx,
        runtime,
        &BuiltinArgs::new(args),
        &mut MultipleValues::new(),
    )
}

fn property(ctx: &ThreadContext, name: Word, key: Word) -> Result<Word, ObjectError> {
    let mut plist = ncl_object::symbol_plist(ctx, name)?;
    for _ in 0..1024 {
        if plist == Word::NIL {
            return Err(ObjectError::Layout);
        }
        let value_cell = ncl_object::cdr(ctx, plist)?;
        if ncl_object::car(ctx, plist)? == key {
            return ncl_object::car(ctx, value_cell);
        }
        plist = ncl_object::cdr(ctx, value_cell)?;
    }
    Err(ObjectError::Layout)
}

#[test]
fn default_initializers_reject_an_unpaired_keyword() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    for (name, leading) in [
        ("%MAKE-INSTANCE-DEFAULT", 1),
        ("%INITIALIZE-INSTANCE-DEFAULT", 1),
        ("%SHARED-INITIALIZE-DEFAULT", 2),
        ("%CHANGE-CLASS-DEFAULT", 2),
        ("%UPDATE-DIFFERENT-CLASS-DEFAULT", 2),
        ("%UPDATE-INSTANCE-FOR-REDEFINED-CLASS-DEFAULT", 4),
    ] {
        let arguments = [Word::NIL; 5];
        assert_eq!(
            call(&runtime, &mut ctx, name, &arguments[..leading + 1]),
            Err(ObjectError::TypeError),
            "{name}"
        );
        assert!(
            matches!(
                ctx.take_pending_lisp_error(),
                Some(LispError::ProgramError(ProgramError::OddKeywordArguments))
            ),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn default_methods_reject_an_invalid_instance_or_generic() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let bad = Word::fixnum(17);
    for (name, arguments) in [
        ("%INITIALIZE-INSTANCE-DEFAULT", vec![bad]),
        ("%SHARED-INITIALIZE-DEFAULT", vec![bad, Word::NIL]),
        ("%UPDATE-DIFFERENT-CLASS-DEFAULT", vec![bad, bad]),
        (
            "%UPDATE-INSTANCE-FOR-REDEFINED-CLASS-DEFAULT",
            vec![bad, Word::NIL, Word::NIL, Word::NIL],
        ),
        ("%ADD-METHOD-DEFAULT", vec![bad, Word::NIL]),
        ("%REMOVE-METHOD-DEFAULT", vec![bad, Word::NIL]),
        ("%COMPUTE-APPLICABLE-METHODS-DEFAULT", vec![bad, Word::NIL]),
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &arguments),
            Err(ObjectError::TypeError),
            "{name}"
        );
        assert!(
            matches!(ctx.take_pending_lisp_error(), Some(LispError::TypeError { datum, .. }) if datum == bad),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn invalid_generic_arguments_leave_the_method_table_unchanged() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let generic = scope.intern(&runtime, "COMMON-LISP", "MAKE-INSTANCE")?;
    let key = scope.intern(&runtime, "NCL", "%CLOS-METHODS")?;
    let name = scope.get(generic).as_word();
    let key_word = scope.get(key).as_word();
    let before = property(scope.context(), name, key_word)?;
    let before = scope.list_to_handle_vec(Local::from_word(before))?;
    for function in [
        "%ADD-METHOD-DEFAULT",
        "%REMOVE-METHOD-DEFAULT",
        "%COMPUTE-APPLICABLE-METHODS-DEFAULT",
    ] {
        assert_eq!(
            call(
                &runtime,
                scope.context_mut(),
                function,
                &[Word::fixnum(17), Word::NIL]
            ),
            Err(ObjectError::TypeError)
        );
        let name = scope.get(generic).as_word();
        let key_word = scope.get(key).as_word();
        let after = property(scope.context(), name, key_word)?;
        let after = scope.list_to_handle_vec(Local::from_word(after))?;
        let actual = after
            .iter()
            .map(|handle| scope.get(*handle).as_word())
            .collect::<Vec<_>>();
        let expected = before
            .iter()
            .map(|handle| scope.get(*handle).as_word())
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
    Ok(())
}

#[test]
fn initialization_argument_check_rejects_a_non_list_of_accepted_keywords() -> Result<(), ObjectError>
{
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let arguments = scope.root_many(&[
        Local::from_word(Word::fixnum(7)),
        Local::from_word(Word::NIL),
    ]);
    let accepted = scope.root(Local::from_word(Word::fixnum(9)));
    assert_eq!(
        ncl_clos::check_initialization_arguments(&mut scope, &runtime, &arguments, accepted),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn default_methods_reject_bad_classes_and_argument_lists() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let bad = Word::fixnum(17);
    for name in [
        "%MAKE-INSTANCES-OBSOLETE-DEFAULT",
        "%FUNCTION-KEYWORDS-DEFAULT",
        "%MAKE-LOAD-FORM-CLASS",
    ] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &[bad]),
            Err(ObjectError::TypeError),
            "{name}"
        );
        let _ = ctx.take_pending_lisp_error();
    }
    assert_eq!(
        call(&runtime, &mut ctx, "%MAKE-INSTANCE-DEFAULT", &[bad]),
        Err(ObjectError::TypeError)
    );
    let _ = ctx.take_pending_lisp_error();
    let generic = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-INSTANCE")
        .ok_or(ObjectError::Layout)?;
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "%COMPUTE-APPLICABLE-METHODS-DEFAULT",
            &[generic, bad]
        ),
        Err(ObjectError::TypeError)
    );
    let _ = ctx.take_pending_lisp_error();
    let standard = runtime
        .class(&mut ctx, "STANDARD-OBJECT")
        .ok_or(ObjectError::Layout)?;
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "%CHANGE-CLASS-DEFAULT",
            &[bad, standard]
        ),
        Err(ObjectError::TypeError)
    );
    assert!(
        matches!(ctx.take_pending_lisp_error(), Some(LispError::TypeError { datum, .. }) if datum == bad)
    );
    let class = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let mut scope = Scope::new(&mut ctx);
    let class: Handle<'_, Word> = scope.root(Local::from_word(class));
    let class_word = scope.get(class).as_word();
    let instance = ncl_clos::make_instance(scope.context_mut(), &runtime, class_word, &[])?;
    let instance: Handle<'_, Word> = scope.root(Local::from_word(instance));
    let builtin_class = runtime
        .class(scope.context_mut(), "INTEGER")
        .ok_or(ObjectError::Layout)?;
    let builtin_class: Handle<'_, Word> = scope.root(Local::from_word(builtin_class));
    let instance_word = scope.get(instance).as_word();
    assert_eq!(
        call(
            &runtime,
            scope.context_mut(),
            "%CHANGE-CLASS-DEFAULT",
            &[instance_word, bad]
        ),
        Err(ObjectError::TypeError)
    );
    let instance_word = scope.get(instance).as_word();
    let builtin_class_word = scope.get(builtin_class).as_word();
    assert_eq!(
        call(
            &runtime,
            scope.context_mut(),
            "%CHANGE-CLASS-DEFAULT",
            &[instance_word, builtin_class_word]
        ),
        Err(ObjectError::TypeError)
    );
    let instance_word = scope.get(instance).as_word();
    assert_eq!(
        ncl_object::instance_class(
            scope.context(),
            ncl_object::Instance::from_word(instance_word)
        )?,
        scope.get(class).as_word()
    );
    Ok(())
}

#[test]
fn method_invocation_and_expansion_reject_malformed_inputs() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let bad = Word::fixnum(5);
    assert!(
        call(
            &runtime,
            &mut ctx,
            "%CLOS-INVOKE-METHOD",
            &[Word::NIL, Word::NIL, bad]
        )
        .is_err()
    );
    assert!(
        call(
            &runtime,
            &mut ctx,
            "%CLOS-EXPAND-CALL-METHOD",
            &[bad, Word::NIL]
        )
        .is_err()
    );
    let mut scope = Scope::new(&mut ctx);
    let call_method = scope.intern(&runtime, "COMMON-LISP", "CALL-METHOD")?;
    let make_method = scope.intern(&runtime, "COMMON-LISP", "MAKE-METHOD")?;
    let nil: Handle<'_, Word> = scope.root(Local::from_word(Word::NIL));
    let invalid: Handle<'_, Word> = scope.root(Local::from_word(bad));
    let make_word = scope.get(make_method).as_word();
    let nil_word = scope.get(nil).as_word();
    let make_parts = scope.root_many(&[Local::from_word(make_word), Local::from_word(nil_word)]);
    let made = scope.make_list(&runtime, &make_parts)?;
    for parts in [
        vec![call_method],
        vec![call_method, invalid],
        vec![call_method, made, invalid],
    ] {
        let locals = parts
            .iter()
            .map(|handle| Local::from_word(scope.get(*handle).as_word()))
            .collect::<Vec<_>>();
        let rooted = scope.root_many(&locals);
        let form = scope.make_list(&runtime, &rooted)?;
        let form = scope.get(form).as_word();
        assert!(
            call(
                &runtime,
                scope.context_mut(),
                "%CLOS-EXPAND-CALL-METHOD",
                &[form, Word::NIL]
            )
            .is_err()
        );
    }
    Ok(())
}
