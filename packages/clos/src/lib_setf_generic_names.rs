/// A `(setf name)` generic function. The CLOS registry keys on a symbol's plist, so the generic
/// lives on a proxy symbol and `(fdefinition '(setf name))` refers to that symbol's function.
struct SetfGenericName<'ctx> {
    proxy: ncl_object::Handle<'ctx>,
    base: ncl_object::Handle<'ctx>,
}

/// Returns `None` for a symbol name.
///
/// # Errors
/// Returns a type error for a cons that is not `(setf symbol)`.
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
        let proxy = uninterned_setf_proxy(scope, runtime, base)?;
        return Ok(Some(SetfGenericName { proxy, base }));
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

/// Returns the proxy of a symbol without a package. Its name does not identify it, so its plist
/// keeps the proxy.
fn uninterned_setf_proxy<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    base: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let key = scope.intern(runtime, "NCL", SETF_GENERIC_PROXY_KEY_NAME)?;
    if let Some(proxy) = symbol_plist_property(scope, base, key)? {
        return Ok(proxy);
    }
    let base_name = symbol_name_string(scope.context(), scope.get(base).as_word())?;
    let proxy_name = format!("(SETF #:{base_name})").chars().collect::<Vec<_>>();
    let proxy_name = scope.make_string(runtime, &proxy_name)?;
    let proxy_name = scope.get(proxy_name).as_word();
    let proxy = ncl_object::make_symbol(scope.context_mut(), runtime, proxy_name)?;
    let proxy = scope.root(ncl_object::Local::from_word(proxy));
    set_symbol_plist_property(scope, runtime, base, key, proxy)?;
    Ok(proxy)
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
