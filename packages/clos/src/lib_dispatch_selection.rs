use super::{
    COMMON_LISP, MethodCombination, MultipleValues, ObjectError, Runtime, Scope, Word,
    dispatch_list_to_handles, dispatch_method_match, dispatch_push_handle, lisp_equal_word,
    method_specializers_equal,
};

pub struct ApplicableMethods {
    pub before: Vec<Word>,
    pub primary: Vec<Word>,
    pub after: Vec<Word>,
    pub around: Vec<Word>,
}

pub struct CustomMethodGroupSelection<'ctx> {
    pub groups: ncl_object::HandleVec<'ctx>,
    pub unmatched_methods: ncl_object::HandleVec<'ctx>,
    pub has_applicable_methods: bool,
}

pub fn collect_applicable_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    combination_kind: MethodCombination,
    order: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<ApplicableMethods, ObjectError> {
    let around_qualifier = scope.intern(runtime, "KEYWORD", "AROUND")?;
    let before_qualifier = scope.intern(runtime, "KEYWORD", "BEFORE")?;
    let after_qualifier = scope.intern(runtime, "KEYWORD", "AFTER")?;
    let argument_words = arguments
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let mut matches = Vec::new();
    for entry in entries.iter().copied() {
        let fields = dispatch_list_to_handles(scope, entry)?;
        let specializers = scope
            .get(*fields.as_slice().first().ok_or(ObjectError::TypeError)?)
            .as_word();
        let function = scope
            .get(*fields.as_slice().get(2).ok_or(ObjectError::TypeError)?)
            .as_word();
        let qualifier_list = *fields.as_slice().get(4).ok_or(ObjectError::TypeError)?;
        if let Some(specificity) =
            dispatch_method_match(scope.context_mut(), runtime, specializers, &argument_words)?
        {
            matches.push((specificity, qualifier_list, function));
        }
    }
    matches.sort_by(|left, right| right.0.cmp(&left.0));
    let mut groups = ApplicableMethods {
        before: Vec::new(),
        primary: Vec::new(),
        after: Vec::new(),
        around: Vec::new(),
    };
    for (_, qualifier_list, function) in matches {
        let qualifiers = dispatch_list_to_handles(scope, qualifier_list)?;
        let qualifier = match qualifiers.as_slice() {
            [] if combination_kind == MethodCombination::Standard => None,
            [qualifier] => Some(scope.get(*qualifier).as_word()),
            // check-added-lines: allow(wildcard) multiple qualifier objects are invalid here.
            _ => return Err(ObjectError::TypeError),
        };
        match combination_kind {
            MethodCombination::Standard => match qualifier {
                None => groups.primary.push(function),
                Some(qualifier) if qualifier == scope.get(around_qualifier).as_word() => {
                    groups.around.push(function);
                }
                Some(qualifier) if qualifier == scope.get(before_qualifier).as_word() => {
                    groups.before.push(function);
                }
                Some(qualifier) if qualifier == scope.get(after_qualifier).as_word() => {
                    groups.after.push(function);
                }
                // check-added-lines: allow(wildcard) standard combination rejects other qualifiers.
                Some(_) => return Err(ObjectError::TypeError),
            },
            // check-added-lines: allow(wildcard) Standard was handled above; remaining combinations are short.
            _ => match qualifier {
                Some(qualifier) if qualifier == scope.get(around_qualifier).as_word() => {
                    groups.around.push(function);
                }
                Some(qualifier) if qualifier == scope.get(combination).as_word() => {
                    groups.primary.push(function);
                }
                // check-added-lines: allow(wildcard) short combinations reject other qualifiers.
                _ => return Err(ObjectError::TypeError),
            },
        }
    }
    groups.after.reverse();
    let most_specific_last = scope.intern(runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
    if combination_kind != MethodCombination::Standard
        && scope.get(order).as_word() == scope.get(most_specific_last).as_word()
    {
        groups.primary.reverse();
    }
    Ok(groups)
}

#[cfg(test)]
pub fn collect_custom_method_groups<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    group_specs: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    Ok(collect_custom_method_group_selection(
        scope,
        runtime,
        group_specs,
        arguments,
        entries,
        caller,
        values,
    )?
    .groups)
}

pub fn collect_custom_method_group_selection<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    group_specs: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<CustomMethodGroupSelection<'ctx>, ObjectError> {
    let specs = dispatch_list_to_handles(scope, group_specs)?;
    let argument_words = arguments
        .iter()
        .map(|argument| scope.get(*argument).as_word())
        .collect::<Vec<_>>();
    let mut method_specificities = Vec::with_capacity(entries.len());
    for entry in entries.iter().copied() {
        let method = dispatch_list_to_handles(scope, entry)?;
        let specializers = scope
            .get(*method.as_slice().first().ok_or(ObjectError::TypeError)?)
            .as_word();
        method_specificities.push(dispatch_method_match(
            scope.context_mut(),
            runtime,
            specializers,
            &argument_words,
        )?);
    }
    let mut method_order = method_specificities
        .iter()
        .enumerate()
        .filter_map(|(index, specificity)| {
            specificity
                .as_ref()
                .map(|specificity| (specificity.clone(), index))
        })
        .collect::<Vec<_>>();
    method_order.sort_by(|left, right| right.0.cmp(&left.0));
    let mut group_patterns = Vec::with_capacity(specs.len());
    for spec in specs.iter().copied() {
        let fields = dispatch_list_to_handles(scope, spec)?;
        let patterns = custom_group_patterns(scope, runtime, &fields)?;
        if patterns.is_empty() {
            return Err(ObjectError::TypeError);
        }
        group_patterns.push(patterns);
    }
    let mut assigned = vec![false; entries.len()];
    let mut matched_groups = vec![Vec::new(); group_patterns.len()];
    for (specificity, entry_index) in &method_order {
        let entry_index = *entry_index;
        let entry = *entries
            .as_slice()
            .get(entry_index)
            .ok_or(ObjectError::Layout)?;
        let method = dispatch_list_to_handles(scope, entry)?;
        let qualifiers = *method.as_slice().get(4).ok_or(ObjectError::TypeError)?;
        for (group_index, patterns) in group_patterns.iter().enumerate() {
            if !custom_qualifier_match(scope, runtime, patterns, qualifiers, caller, values)? {
                continue;
            }
            let matched_methods = matched_groups.get(group_index).ok_or(ObjectError::Layout)?;
            let specializers = scope
                .get(*method.as_slice().first().ok_or(ObjectError::TypeError)?)
                .as_word();
            let qualifiers = scope.get(qualifiers).as_word();
            validate_qualifier_order(scope, runtime, specializers, qualifiers, matched_methods)?;
            *assigned.get_mut(entry_index).ok_or(ObjectError::Layout)? = true;
            matched_groups
                .get_mut(group_index)
                .ok_or(ObjectError::Layout)?
                .push((specificity.clone(), entry));
            break;
        }
    }
    let mut groups = scope.root_many(&[]);
    for mut matched_methods in matched_groups {
        matched_methods.sort_by(|left, right| right.0.cmp(&left.0));
        let mut methods = scope.root_many(&[]);
        for (_, method) in matched_methods {
            dispatch_push_handle(scope, &mut methods, method);
        }
        let method_list = scope.make_list(runtime, &methods)?;
        dispatch_push_handle(scope, &mut groups, method_list);
    }
    let unmatched_methods =
        collect_unmatched_custom_methods(scope, entries, &assigned, &method_specificities)?;
    Ok(CustomMethodGroupSelection {
        groups,
        unmatched_methods,
        has_applicable_methods: method_specificities.iter().any(Option::is_some),
    })
}

fn collect_unmatched_custom_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
    assigned: &[bool],
    specificities: &[Option<Vec<usize>>],
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let mut unmatched_methods = scope.root_many(&[]);
    for ((assigned, specificity), entry) in assigned
        .iter()
        .zip(specificities)
        .zip(entries.iter().copied())
    {
        if specificity.is_none() || *assigned {
            continue;
        }
        let method_fields = dispatch_list_to_handles(scope, entry)?;
        let method = *method_fields
            .as_slice()
            .get(3)
            .ok_or(ObjectError::TypeError)?;
        dispatch_push_handle(scope, &mut unmatched_methods, method);
    }
    Ok(unmatched_methods)
}

fn validate_qualifier_order<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    specializers: Word,
    qualifiers: Word,
    matched_methods: &[(Vec<usize>, ncl_object::Handle<'ctx>)],
) -> Result<(), ObjectError> {
    for (_, previous_entry) in matched_methods {
        let previous_method = dispatch_list_to_handles(scope, *previous_entry)?;
        let previous_specializers = scope
            .get(
                *previous_method
                    .as_slice()
                    .first()
                    .ok_or(ObjectError::TypeError)?,
            )
            .as_word();
        if !method_specializers_equal(
            scope.context_mut(),
            runtime,
            specializers,
            previous_specializers,
        )? {
            continue;
        }
        let previous_qualifiers = scope
            .get(
                *previous_method
                    .as_slice()
                    .get(4)
                    .ok_or(ObjectError::TypeError)?,
            )
            .as_word();
        if lisp_equal_word(scope.context(), qualifiers, previous_qualifiers, 0)? {
            continue;
        }
        let format_control = scope.make_string(
            runtime,
            &"Methods with identical specializers and distinct qualifiers have ambiguous order in one method group."
                .chars()
                .collect::<Vec<_>>(),
        )?;
        let error = ncl_object::LispError::SimpleError {
            format_control: scope.get(format_control).as_word(),
            format_arguments: Word::NIL,
        };
        scope.context_mut().set_pending_lisp_error(error);
        return Err(ObjectError::TypeError);
    }
    Ok(())
}

fn custom_qualifier_match<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    patterns: &[ncl_object::Handle<'ctx>],
    qualifiers: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<bool, ObjectError> {
    let wildcard = scope.intern(runtime, COMMON_LISP, "*")?;
    let wildcard_word = scope.get(wildcard).as_word();
    for pattern in patterns.iter().copied() {
        let pattern_word = scope.get(pattern).as_word();
        if pattern_word == wildcard_word {
            return Ok(true);
        }
        if pattern_word == Word::NIL || pattern_word.is_cons() {
            if custom_qualifier_pattern_matches(
                scope,
                pattern_word,
                scope.get(qualifiers).as_word(),
                wildcard_word,
            )? {
                return Ok(true);
            }
            continue;
        }
        let function = super::symbol_function(scope.context(), pattern_word)?;
        let function = scope.root(ncl_object::Local::from_word(function));
        let args = scope.root_many(&[ncl_object::Local::from_word(
            scope.get(qualifiers).as_word(),
        )]);
        let result = scope.call_function(runtime, function, &args, caller, values)?;
        if scope.get(result).as_word() != Word::NIL {
            return Ok(true);
        }
    }
    Ok(false)
}

fn custom_group_patterns<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    fields: &ncl_object::HandleVec<'ctx>,
) -> Result<Vec<ncl_object::Handle<'ctx>>, ObjectError> {
    let mut patterns = Vec::new();
    for field in fields.as_slice().iter().copied().skip(1) {
        let word = scope.get(field).as_word();
        if is_group_option_keyword(scope, runtime, word)? {
            break;
        }
        patterns.push(field);
    }
    Ok(patterns)
}

fn custom_qualifier_pattern_matches(
    scope: &Scope<'_>,
    pattern: Word,
    qualifiers: Word,
    wildcard: Word,
) -> Result<bool, ObjectError> {
    let mut pattern_cursor = pattern;
    let mut qualifier_cursor = qualifiers;
    while pattern_cursor.is_cons() {
        if !qualifier_cursor.is_cons() {
            return Ok(false);
        }
        let pattern_value = ncl_object::car(scope.context(), pattern_cursor)?;
        let qualifier_value = ncl_object::car(scope.context(), qualifier_cursor)?;
        if pattern_value != wildcard
            && !lisp_equal_word(scope.context(), pattern_value, qualifier_value, 0)?
        {
            return Ok(false);
        }
        pattern_cursor = ncl_object::cdr(scope.context(), pattern_cursor)?;
        qualifier_cursor = ncl_object::cdr(scope.context(), qualifier_cursor)?;
    }
    if pattern_cursor == wildcard {
        return Ok(true);
    }
    Ok(pattern_cursor == Word::NIL && qualifier_cursor == Word::NIL)
}

fn is_group_option_keyword(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    symbol: Word,
) -> Result<bool, ObjectError> {
    if !matches!(
        ncl_object::classify_object(scope.context(), symbol),
        ncl_object::ObjectRef::Symbol(_)
    ) {
        return Ok(false);
    }
    let order = scope.intern(runtime, "KEYWORD", "ORDER")?;
    let required = scope.intern(runtime, "KEYWORD", "REQUIRED")?;
    let description = scope.intern(runtime, "KEYWORD", "DESCRIPTION")?;
    let symbol: ncl_object::Handle<'_, Word> =
        scope.root(ncl_object::Local::<Word>::from_word(symbol));
    Ok(scope.get(symbol).as_word() == scope.get(order).as_word()
        || scope.get(symbol).as_word() == scope.get(required).as_word()
        || scope.get(symbol).as_word() == scope.get(description).as_word())
}
