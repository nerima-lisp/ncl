use ncl_object::{BuiltinArgs, FunctionObject, LispError, Local, MultipleValues, ObjectError, ProgramError, Runtime, Scope, ThreadContext, Word};

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, "NCL-MOP", name).ok_or(ObjectError::Layout)?;
    let implementation = runtime.builtin_implementation(ctx, FunctionObject::try_from(function)?).ok_or(ObjectError::Layout)?;
    (implementation.function)(ctx, runtime, &BuiltinArgs::new(args), &mut MultipleValues::new())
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
        assert_eq!(call(&runtime, &mut ctx, name, &arguments[..leading + 1]), Err(ObjectError::TypeError), "{name}");
        assert!(matches!(ctx.take_pending_lisp_error(), Some(LispError::ProgramError(ProgramError::OddKeywordArguments))), "{name}");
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
        ("%UPDATE-INSTANCE-FOR-REDEFINED-CLASS-DEFAULT", vec![bad, Word::NIL, Word::NIL, Word::NIL]),
        ("%ADD-METHOD-DEFAULT", vec![bad, Word::NIL]),
        ("%REMOVE-METHOD-DEFAULT", vec![bad, Word::NIL]),
        ("%COMPUTE-APPLICABLE-METHODS-DEFAULT", vec![bad, Word::NIL]),
    ] {
        assert_eq!(call(&runtime, &mut ctx, name, &arguments), Err(ObjectError::TypeError), "{name}");
        assert!(matches!(ctx.take_pending_lisp_error(), Some(LispError::TypeError { datum, .. }) if datum == bad), "{name}");
    }
    Ok(())
}

#[test]
fn initialization_argument_check_rejects_a_non_list_of_accepted_keywords() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let arguments = scope.root_many(&[Local::from_word(Word::fixnum(7)), Local::from_word(Word::NIL)]);
    let accepted = scope.root(Local::from_word(Word::fixnum(9)));
    assert_eq!(ncl_clos::check_initialization_arguments(&mut scope, &runtime, &arguments, accepted), Err(ObjectError::TypeError));
    Ok(())
}
