fn reinitialize_instance_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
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
    update_supplied_slots(&mut scope, instance, class, &initargs)?;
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
