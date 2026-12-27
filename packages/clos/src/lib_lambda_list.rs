/// The parts of a generic function or method lambda list that CLHS 7.6.4 and
/// 7.6.5 compare.
struct LambdaShape<'ctx> {
    required: usize,
    optional: usize,
    rest: bool,
    key: bool,
    keywords: Vec<ncl_object::Handle<'ctx>>,
    allow_other_keys: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LambdaSection {
    Required,
    Optional,
    Rest,
    Key,
    Aux,
}

fn lambda_shape<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    lambda_list: ncl_object::Handle<'ctx>,
) -> Result<LambdaShape<'ctx>, ObjectError> {
    let mut shape = LambdaShape {
        required: 0,
        optional: 0,
        rest: false,
        key: false,
        keywords: Vec::new(),
        allow_other_keys: false,
    };
    let mut section = LambdaSection::Required;
    let parameters = dispatch_list_to_handles(scope, lambda_list)?;
    for parameter in parameters.iter().copied() {
        let word = scope.get(parameter).as_word();
        let marker = if matches!(classify_object(scope.context(), word), ObjectRef::Symbol(_)) {
            symbol_name_string(scope.context(), word)?
        } else {
            String::new()
        };
        match marker.as_str() {
            "&OPTIONAL" => section = LambdaSection::Optional,
            "&REST" => {
                section = LambdaSection::Rest;
                shape.rest = true;
            }
            "&KEY" => {
                section = LambdaSection::Key;
                shape.key = true;
            }
            "&ALLOW-OTHER-KEYS" => shape.allow_other_keys = true,
            "&AUX" => section = LambdaSection::Aux,
            // check-added-lines: allow(wildcard) every other element is a parameter
            _ => match section {
                LambdaSection::Required => shape.required += 1,
                LambdaSection::Optional => shape.optional += 1,
                LambdaSection::Key => {
                    let keyword = parameter_keyword(scope, runtime, parameter)?;
                    shape.keywords.push(keyword);
                }
                LambdaSection::Rest | LambdaSection::Aux => {}
            },
        }
    }
    Ok(shape)
}

/// The keyword of `var`, `(var init)` or `((keyword var) init)`.
fn parameter_keyword<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameter: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut word = scope.get(parameter).as_word();
    if word.is_cons() {
        word = car(scope.context(), word)?;
        if word.is_cons() {
            let keyword = car(scope.context(), word)?;
            return Ok(scope.root(Local::from_word(keyword)));
        }
    }
    let name = symbol_name_string(scope.context(), word)?;
    scope.intern(runtime, "KEYWORD", &name)
}

fn contains_word<'ctx>(
    scope: &Scope<'ctx>,
    handles: &[ncl_object::Handle<'ctx>],
    word: Word,
) -> bool {
    handles
        .iter()
        .any(|handle| scope.get(*handle).as_word() == word)
}

/// CLHS 7.6.4: whether a method lambda list is congruent with its generic function's.
fn congruent<'ctx>(
    scope: &Scope<'ctx>,
    generic: &LambdaShape<'ctx>,
    method: &LambdaShape<'ctx>,
) -> bool {
    if generic.required != method.required
        || generic.optional != method.optional
        || (generic.rest || generic.key) != (method.rest || method.key)
    {
        return false;
    }
    let accepts_any = method.allow_other_keys || (method.rest && !method.key);
    accepts_any
        || generic.keywords.iter().all(|keyword| {
            let word = scope.get(*keyword).as_word();
            contains_word(scope, &method.keywords, word)
        })
}

/// The recorded lambda list of the generic function `name`, when it is known.
fn generic_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let key = scope.intern(runtime, "NCL", GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME)?;
    Ok(symbol_plist_property(scope, name, key)?
        .filter(|value| scope.get(*value).as_word() != Word::TRUE))
}

/// Signal an error unless the method of `entry` fits the lambda list of `generic`.
fn require_congruent<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generic: ncl_object::Handle<'ctx>,
    entry: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let fields = dispatch_list_to_handles(scope, entry)?;
    let method = *fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
    if scope.get(method).as_word() == Word::TRUE {
        return Ok(());
    }
    let generic = lambda_shape(scope, runtime, generic)?;
    let method = lambda_shape(scope, runtime, method)?;
    if congruent(scope, &generic, &method) {
        Ok(())
    } else {
        Err(defgeneric_program_error(scope))
    }
}

/// The keyword arguments that CLHS 7.6.5 lets a call pass.
enum CallKeywords<'ctx> {
    /// Neither the generic function nor an applicable method has `&KEY`.
    Unchecked,
    Any,
    Only(Vec<ncl_object::Handle<'ctx>>),
}

fn call_keywords<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generic: LambdaShape<'ctx>,
    applicable: Vec<lib_dispatch_selection::ApplicableEntry<'ctx>>,
) -> Result<CallKeywords<'ctx>, ObjectError> {
    let mut takes_keywords = generic.key;
    let mut any_keyword = generic.allow_other_keys;
    let mut keywords = generic.keywords;
    for entry in applicable {
        let method = *entry.fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
        if scope.get(method).as_word() == Word::TRUE {
            any_keyword = true;
            continue;
        }
        let method = lambda_shape(scope, runtime, method)?;
        takes_keywords |= method.key;
        any_keyword |= method.allow_other_keys;
        keywords.extend(method.keywords);
    }
    Ok(match (takes_keywords, any_keyword) {
        (false, _) => CallKeywords::Unchecked,
        (true, true) => CallKeywords::Any,
        (true, false) => CallKeywords::Only(keywords),
    })
}

/// CLHS 7.6.5: check the argument count and keyword arguments of a generic call.
fn check_generic_call<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<(), ObjectError> {
    let Some(lambda_list) = generic_lambda_list(scope, runtime, name)? else {
        return Ok(());
    };
    let generic = lambda_shape(scope, runtime, lambda_list)?;
    let supplied = arguments.len();
    let positional = generic.required + generic.optional;
    let variadic = generic.rest || generic.key;
    if supplied < generic.required || (!variadic && supplied > positional) {
        return Err(defgeneric_program_error(scope));
    }
    if !variadic || supplied <= positional {
        return Ok(());
    }
    let applicable =
        lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, entries)?;
    if applicable.is_empty() {
        return Ok(());
    }
    let (mut any_keyword, keywords) = match call_keywords(scope, runtime, generic, applicable)? {
        CallKeywords::Unchecked => return Ok(()),
        CallKeywords::Any => (true, Vec::new()),
        CallKeywords::Only(keywords) => (false, keywords),
    };
    let allow = scope.intern(runtime, "KEYWORD", "ALLOW-OTHER-KEYS")?;
    let words = arguments
        .iter()
        .skip(positional)
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let (pairs, remainder) = words.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(defgeneric_program_error(scope));
    }
    let allow = scope.get(allow).as_word();
    any_keyword |= pairs
        .iter()
        .find(|[key, _]| *key == allow)
        .is_some_and(|[_, value]| *value != Word::NIL);
    for &[key, _] in pairs {
        if !any_keyword && key != allow && !contains_word(scope, &keywords, key) {
            return Err(defgeneric_program_error(scope));
        }
    }
    Ok(())
}

/// The initialization arguments that CLHS 7.1.2 lets a caller supply.
///
/// It is a list of the `declared` ones and the `&KEY` names of every method
/// applicable to one of the `calls`, or `T` when such a method takes any keyword.
///
/// # Errors
/// Returns an object error for a malformed registry.
pub fn accepted_initialization_arguments<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    declared: Vec<ncl_object::Handle<'ctx>>,
    calls: &[(&str, ncl_object::HandleVec<'ctx>)],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut keywords = declared;
    for (name, arguments) in calls {
        let name = scope.intern(runtime, COMMON_LISP, name)?;
        let registry = method_registry(scope, runtime, name)?;
        let entries = dispatch_list_to_handles(scope, registry)?;
        for entry in
            lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, &entries)?
        {
            let lambda_list = *entry.fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
            // The system supplied methods carry no lambda list.
            if scope.get(lambda_list).as_word() == Word::TRUE {
                continue;
            }
            let shape = lambda_shape(scope, runtime, lambda_list)?;
            if shape.allow_other_keys {
                return Ok(scope.root(Local::from_word(Word::TRUE)));
            }
            keywords.extend(shape.keywords);
        }
    }
    let mut accepted = scope.root_many(&[]);
    for keyword in keywords {
        dispatch_push_handle(scope, &mut accepted, keyword);
    }
    scope.make_list(runtime, &accepted)
}

/// Tests whether ALLOCATE-INSTANCE has an applicable method besides its default.
///
/// # Errors
/// Returns an object error for a malformed registry.
pub fn allocation_has_user_method<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
) -> Result<bool, ObjectError> {
    let name = scope.intern(runtime, COMMON_LISP, "ALLOCATE-INSTANCE")?;
    let current = symbol_function(scope.context(), scope.get(name).as_word())?;
    let current = scope.root(Local::from_word(current));
    if generic_function_name(scope, runtime, current)?
        .is_none_or(|registered| scope.get(registered).as_word() != scope.get(name).as_word())
    {
        return Ok(true);
    }
    let default = scope.intern(runtime, "NCL-MOP", "%ALLOCATE-INSTANCE-DEFAULT")?;
    let function = symbol_function(scope.context(), scope.get(default).as_word())?;
    let function: Handle<'_, Word> = scope.root(Local::from_word(function));
    let class_word = scope.get(class).as_word();
    let name_word = scope.get(name).as_word();
    let first = cached_call(scope.context_mut(), name_word, &[class_word], None)?;
    let cached = match first {
        CacheLookup::Found(call) => Some(call),
        CacheLookup::NeedsClasses(count) => {
            let class_word = scope.get(class).as_word();
            let arguments = root_words(scope, &[class_word]);
            let classes = selector_classes(scope, runtime, &arguments, count)?;
            let words = handle_words(scope, &arguments);
            let classes = handle_words(scope, &classes);
            let name_word = scope.get(name).as_word();
            match cached_call(scope.context_mut(), name_word, &words, Some(&classes))? {
                CacheLookup::Found(call) => Some(call),
                CacheLookup::Missing | CacheLookup::NeedsClasses(_) => None,
            }
        }
        CacheLookup::Missing => None,
    };
    if let Some(call) = cached {
        return Ok(!matches!(call,
            SelectedCall::Method { function: selected, next: Word::NIL, builtin: true }
                if selected == scope.get(function).as_word()));
    }
    let registry = method_registry(scope, runtime, name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    let class_word = scope.get(class).as_word();
    let arguments = root_words(scope, &[class_word]);
    let mut has_default = false;
    for entry in lib_dispatch_selection::applicable_entries(scope, runtime, name, &arguments, &entries)? {
        let method = *entry.fields.as_slice().get(2).ok_or(ObjectError::Layout)?;
        let qualifiers = *entry.fields.as_slice().get(4).ok_or(ObjectError::Layout)?;
        if has_default
            || scope.get(method).as_word() != scope.get(function).as_word()
            || scope.get(qualifiers).as_word() != Word::NIL
        {
            return Ok(true);
        }
        has_default = true;
    }
    Ok(!has_default)
}

/// Computes accepted initargs for a new instance without allocating it.
///
/// # Errors
/// Returns an object error for a malformed class or method registry.
pub fn accepted_new_instance_arguments<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
    declared: Vec<ncl_object::Handle<'ctx>>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut keywords = declared;
    const NAMES: [&str; 3] = ["ALLOCATE-INSTANCE", "INITIALIZE-INSTANCE", "SHARED-INITIALIZE"];
    for name in NAMES {
        let symbol = scope.intern(runtime, COMMON_LISP, name)?;
        let registry = method_registry(scope, runtime, symbol)?;
        let entries = dispatch_list_to_handles(scope, registry)?;
        for entry in entries.iter().copied() {
            let fields = dispatch_list_to_handles(scope, entry)?;
            let specializers = *fields.as_slice().first().ok_or(ObjectError::Layout)?;
            let specializers = scope.get(specializers).as_word();
            let class_word = scope.get(class).as_word();
            let applicable = if name == "ALLOCATE-INSTANCE" {
                dispatch_method_match(scope.context_mut(), runtime, specializers, &[class_word])?.is_some()
            } else {
                let trailing: &[Word] = if name == "SHARED-INITIALIZE" { &[Word::TRUE] } else { &[] };
                dispatch_future_instance_match(scope.context_mut(), runtime, specializers, class_word, trailing)?
            };
            if !applicable { continue; }
            let lambda_list = *fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
            if scope.get(lambda_list).as_word() == Word::TRUE { continue; }
            let shape = lambda_shape(scope, runtime, lambda_list)?;
            if shape.allow_other_keys { return Ok(scope.root(Local::from_word(Word::TRUE))); }
            keywords.extend(shape.keywords);
        }
    }
    let mut accepted = scope.root_many(&[]);
    for keyword in keywords { dispatch_push_handle(scope, &mut accepted, keyword); }
    scope.make_list(runtime, &accepted)
}

/// CLHS 7.1.2: signals PROGRAM-ERROR for an initialization argument that is not
/// one of `accepted`, which `accepted_initialization_arguments` returned.
///
/// # Errors
/// Returns an object error for an invalid argument.
pub fn check_initialization_arguments<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    initargs: &ncl_object::HandleVec<'ctx>,
    accepted: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let allow = scope.intern(runtime, "KEYWORD", "ALLOW-OTHER-KEYS")?;
    let words = handle_words(scope, initargs);
    let (pairs, remainder) = words.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(defgeneric_program_error(scope));
    }
    let [allow, accepted] = [allow, accepted].map(|handle| scope.get(handle).as_word());
    let any_keyword = accepted == Word::TRUE
        || pairs
            .iter()
            .find(|[key, _]| *key == allow)
            .is_some_and(|[_, value]| *value != Word::NIL);
    if any_keyword {
        return Ok(());
    }
    let accepted = form_elements(scope.context(), accepted)?;
    if pairs
        .iter()
        .all(|[key, _]| *key == allow || accepted.contains(key))
    {
        Ok(())
    } else {
        Err(defgeneric_program_error(scope))
    }
}

/// The lambda list of a generic function that DEFMETHOD creates: the method's
/// required and optional variables, its rest variable, and `&KEY` without names.
fn implicit_generic_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    method_lambda_list: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut result = scope.root_many(&[]);
    let mut section = LambdaSection::Required;
    for parameter in method_lambda_list.iter().copied() {
        let word = scope.get(parameter).as_word();
        let marker = if matches!(classify_object(scope.context(), word), ObjectRef::Symbol(_)) {
            symbol_name_string(scope.context(), word)?
        } else {
            String::new()
        };
        match marker.as_str() {
            "&OPTIONAL" => section = LambdaSection::Optional,
            "&REST" => section = LambdaSection::Rest,
            "&KEY" => section = LambdaSection::Key,
            "&ALLOW-OTHER-KEYS" => continue,
            "&AUX" => break,
            // check-added-lines: allow(wildcard) every other element is a parameter
            _ => match section {
                LambdaSection::Optional if word.is_cons() => {
                    let variable = car(scope.context(), word)?;
                    let variable = scope.root(Local::from_word(variable));
                    macro_push_handle(scope, &mut result, variable);
                    continue;
                }
                LambdaSection::Key => continue,
                LambdaSection::Required
                | LambdaSection::Optional
                | LambdaSection::Rest
                | LambdaSection::Aux => {}
            },
        }
        macro_push_handle(scope, &mut result, parameter);
    }
    scope.make_list(runtime, &result)
}

/// Add `&ALLOW-OTHER-KEYS` to a method's `&KEY` lambda list: the generic
/// function, not the method, rejects unknown keywords.
fn method_parameters_allowing_keys<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameters: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let [key, allow, aux] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "&KEY"),
            (COMMON_LISP, "&ALLOW-OTHER-KEYS"),
            (COMMON_LISP, "&AUX"),
        ],
    )?;
    let words = parameters
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let needs_marker =
        words.contains(&scope.get(key).as_word()) && !words.contains(&scope.get(allow).as_word());
    let aux_word = scope.get(aux).as_word();
    let end = words
        .iter()
        .position(|word| *word == aux_word)
        .unwrap_or(words.len());
    let mut result = scope.root_many(&[]);
    for (index, parameter) in parameters.iter().copied().enumerate() {
        if needs_marker && index == end {
            macro_push_handle(scope, &mut result, allow);
        }
        macro_push_handle(scope, &mut result, parameter);
    }
    if needs_marker && end == words.len() {
        macro_push_handle(scope, &mut result, allow);
    }
    Ok(result)
}
