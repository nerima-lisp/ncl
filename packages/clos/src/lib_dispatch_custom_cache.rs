use super::{
    Local, ObjectError, Runtime, Scope, Word, dispatch_list_to_handles, dispatch_push_handle,
    set_symbol_plist_property, symbol_plist_property,
};

const EFFECTIVE_METHOD_CACHE_KEY_NAME: &str = "%CLOS-EFFECTIVE-METHOD-CACHE";

pub struct EffectiveMethodCacheKey<'a, 'ctx> {
    pub generic_name: ncl_object::Handle<'ctx>,
    pub builder: ncl_object::Handle<'ctx>,
    pub options: ncl_object::Handle<'ctx>,
    pub generic_function: ncl_object::Handle<'ctx>,
    pub groups: &'a ncl_object::HandleVec<'ctx>,
    pub unmatched_methods: &'a ncl_object::HandleVec<'ctx>,
}

pub fn cached_effective_method<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    key: &EffectiveMethodCacheKey<'_, 'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let key_symbol = scope.intern(runtime, "NCL", EFFECTIVE_METHOD_CACHE_KEY_NAME)?;
    let Some(cache) = symbol_plist_property(scope, key.generic_name, key_symbol)? else {
        return Ok(None);
    };
    for entry in dispatch_list_to_handles(scope, cache)?.iter().copied() {
        let fields = dispatch_list_to_handles(scope, entry)?;
        let [
            cached_builder,
            cached_options,
            cached_generic_function,
            cached_groups,
            cached_unmatched_methods,
            cached_method,
        ] = fields.as_slice()
        else {
            continue;
        };
        if scope.get(*cached_builder).as_word() != scope.get(key.builder).as_word()
            || scope.get(*cached_options).as_word() != scope.get(key.options).as_word()
            || scope.get(*cached_generic_function).as_word()
                != scope.get(key.generic_function).as_word()
        {
            continue;
        }
        if same_method_groups(scope, *cached_groups, key.groups)?
            && same_methods(scope, *cached_unmatched_methods, key.unmatched_methods)?
        {
            return Ok(Some(*cached_method));
        }
    }
    Ok(None)
}

pub fn cache_effective_method<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    key: &EffectiveMethodCacheKey<'_, 'ctx>,
    function: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let key_symbol = scope.intern(runtime, "NCL", EFFECTIVE_METHOD_CACHE_KEY_NAME)?;
    let old_cache_word = symbol_plist_property(scope, key.generic_name, key_symbol)?
        .map_or(Word::NIL, |cache| scope.get(cache).as_word());
    let old_cache = scope.root(Local::from_word(old_cache_word));
    let groups = scope.make_list(runtime, key.groups)?;
    let unmatched_methods = scope.make_list(runtime, key.unmatched_methods)?;
    let mut fields = scope.root_many(&[]);
    let cache_fields = [
        key.builder,
        key.options,
        key.generic_function,
        groups,
        unmatched_methods,
        function,
    ];
    for field in cache_fields {
        dispatch_push_handle(scope, &mut fields, field);
    }
    let entry = scope.make_list(runtime, &fields)?;
    let cache = scope.make_cons(runtime, entry, old_cache)?;
    set_symbol_plist_property(scope, runtime, key.generic_name, key_symbol, cache)
}

fn same_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    cached: ncl_object::Handle<'ctx>,
    current: &ncl_object::HandleVec<'ctx>,
) -> Result<bool, ObjectError> {
    let cached_methods = dispatch_list_to_handles(scope, cached)?;
    if cached_methods.len() != current.len() {
        return Ok(false);
    }
    Ok(cached_methods
        .iter()
        .copied()
        .zip(current.iter().copied())
        .all(|(cached, current)| scope.get(cached).as_word() == scope.get(current).as_word()))
}

fn same_method_groups<'ctx>(
    scope: &mut Scope<'ctx>,
    cached: ncl_object::Handle<'ctx>,
    current: &ncl_object::HandleVec<'ctx>,
) -> Result<bool, ObjectError> {
    let cached_groups = dispatch_list_to_handles(scope, cached)?;
    if cached_groups.len() != current.len() {
        return Ok(false);
    }
    for (cached_group, current_group) in cached_groups.iter().copied().zip(current.iter().copied())
    {
        let cached_methods = dispatch_list_to_handles(scope, cached_group)?;
        let current_methods = dispatch_list_to_handles(scope, current_group)?;
        if cached_methods.len() != current_methods.len() {
            return Ok(false);
        }
        for (cached, current) in cached_methods
            .iter()
            .copied()
            .zip(current_methods.iter().copied())
        {
            if scope.get(cached).as_word() != scope.get(current).as_word() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
