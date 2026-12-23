/// A `(setf name)` generic function. The CLOS registry keys on a symbol's plist, so the generic
/// lives on a proxy symbol and `(fdefinition '(setf name))` refers to that symbol's function.
struct SetfGenericName<'ctx> {
    proxy: ncl_object::Handle<'ctx>,
    base: ncl_object::Handle<'ctx>,
}

/// Returns `None` for a symbol name.
///
/// # Errors
/// Returns a type error for a cons that is not `(setf symbol)`, and for an uninterned base symbol,
/// which has no package-qualified name to derive the proxy from.
fn setf_generic_name<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Option<SetfGenericName<'ctx>>, ObjectError> {
    let word = scope.get(name).as_word();
    if !word.is_cons() {
        return Ok(None);
    }
    let (base, _) = ncl_object::function_name_base(scope.context_mut(), runtime, word)?;
    let base = scope.root(ncl_object::Local::from_word(base));
    let package = ncl_object::symbol_package(scope.context(), scope.get(base).as_word())?;
    if package == Word::NIL {
        return Err(ObjectError::TypeError);
    }
    let package_name = ncl_object::Package::from_word(package).name(scope.context())?;
    let proxy_name = format!(
        "(SETF {}::{})",
        string_text(scope.context(), package_name)?,
        symbol_name_string(scope.context(), scope.get(base).as_word())?
    );
    let proxy = scope.intern(runtime, "NCL", &proxy_name)?;
    Ok(Some(SetfGenericName { proxy, base }))
}

/// Builds `(setf (fdefinition '(setf name)) (function proxy))`.
fn setf_generic_alias<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    written_name: ncl_object::Handle<'ctx>,
    proxy: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let setf = scope.intern(runtime, COMMON_LISP, "SETF")?;
    let fdefinition = scope.intern(runtime, COMMON_LISP, "FDEFINITION")?;
    let function_operator = scope.intern(runtime, COMMON_LISP, "FUNCTION")?;
    let quoted_name = quoted(scope, runtime, written_name)?;
    let place = make_form(scope, runtime, &[fdefinition, quoted_name])?;
    let function = make_form(scope, runtime, &[function_operator, proxy])?;
    make_form(scope, runtime, &[setf, place, function])
}
