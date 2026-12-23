/// Builds the form that yields a method's registry specializer list. The form of an
/// `(eql form)` specializer is evaluated once, when the method definition is evaluated.
fn specializers_form<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    list: ncl_object::Handle<'ctx>,
    specializers: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [eql] = intern_names(scope, runtime, [(COMMON_LISP, "EQL")])?;
    let quoted_eql = quoted(scope, runtime, eql)?;
    let mut entries = scope.root_many(&[]);
    macro_push_handle(scope, &mut entries, list);
    for field in specializers.iter().copied() {
        let parts = macro_list_to_handles(scope, field)?;
        let value_form = match parts.as_slice() {
            [_, designator, ..] if scope.get(*designator).as_word().is_cons() => {
                dispatch_eql_specializer(scope.context(), scope.get(*designator).as_word())?
            }
            [] | [_] | [_, _, ..] => None,
        };
        let entry = match (parts.as_slice().first().copied(), value_form) {
            (Some(parameter), Some(value_form)) => {
                let value_form = scope.root(ncl_object::Local::from_word(value_form));
                let eql_form = make_form(scope, runtime, &[list, quoted_eql, value_form])?;
                let parameter = quoted(scope, runtime, parameter)?;
                make_form(scope, runtime, &[list, parameter, eql_form])?
            }
            (None, _) | (Some(_), None) => quoted(scope, runtime, field)?,
        };
        macro_push_handle(scope, &mut entries, entry);
    }
    scope.make_list(runtime, &entries)
}
