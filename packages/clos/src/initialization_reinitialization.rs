fn reinitialize_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance_handle: Handle<'_, Word> = scope.root(Local::from_word(args.required(0)?));
    let instance_word = scope.get(instance_handle).as_word();
    let initargs = rooted_initargs(&mut scope, args, 1)?;
    let instance = instance_argument(scope.context_mut(), instance_word)?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(ncl_object::instance_class(
        scope.context(),
        instance,
    )?));
    if is_standard_class(scope.context(), scope.get(class).as_word())? {
        let instance_word = scope.get(instance_handle).as_word();
        let calls = [
            ("REINITIALIZE-INSTANCE", vec![instance_word]),
            ("SHARED-INITIALIZE", vec![instance_word, Word::NIL]),
        ];
        check_initargs(&mut scope, runtime, class, &initargs, calls)?;
    }
    let no_slots = scope.root(Local::from_word(Word::NIL));
    let arguments = rooted_arguments(&mut scope, &[instance_handle, no_slots], &initargs);
    call_common_lisp(&mut scope, runtime, "SHARED-INITIALIZE", &arguments, values)?;
    values.clear();
    Ok(scope.get(instance_handle).as_word())
}

fn update_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    reinitialize_instance_builtin(ctx, runtime, args, values)
}
