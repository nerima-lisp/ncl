/// Builds the form that yields one method-registry specializer entry. The form of an
/// `(eql form)` specializer is evaluated once, when the method definition is evaluated.
fn specializer_entry_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    field: ncl_object::Handle<'ctx>,
    fields: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [parameter, designator, ..] = fields.as_slice() else {
        return quoted(scope, runtime, field);
    };
    let (parameter, designator) = (*parameter, *designator);
    let designator_word = scope.get(designator).as_word();
    if !designator_word.is_cons() {
        return quoted(scope, runtime, field);
    }
    let Some(value_form) = dispatch_eql_specializer(scope.context(), designator_word)? else {
        return quoted(scope, runtime, field);
    };
    let value_form = scope.root(ncl_object::Local::from_word(value_form));
    let list = scope.intern(runtime, COMMON_LISP, "LIST")?;
    let eql = scope.intern(runtime, COMMON_LISP, "EQL")?;
    let quoted_eql = quoted(scope, runtime, eql)?;
    let eql_form = make_form(scope, runtime, &[list, quoted_eql, value_form])?;
    let quoted_parameter = quoted(scope, runtime, parameter)?;
    make_form(scope, runtime, &[list, quoted_parameter, eql_form])
}

fn list_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    list: ncl_object::Handle<'ctx>,
    elements: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut values = scope.root_many(&[]);
    macro_push_handle(scope, &mut values, list);
    for element in elements.iter().copied() {
        macro_push_handle(scope, &mut values, element);
    }
    scope.make_list(runtime, &values)
}
