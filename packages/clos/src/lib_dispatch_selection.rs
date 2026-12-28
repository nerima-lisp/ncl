use super::{
    MethodCombination, ObjectError, Runtime, Scope, Word, argument_precedence,
    dispatch_list_to_handles, dispatch_method_match, existing_or_intern, specificity_in_order,
};

pub struct ApplicableMethods {
    pub before: Vec<Word>,
    pub primary: Vec<Word>,
    pub after: Vec<Word>,
    pub around: Vec<Word>,
}

pub struct ApplicableEntry<'ctx> {
    pub fields: ncl_object::HandleVec<'ctx>,
    function: ncl_object::Handle<'ctx>,
    qualifier_list: ncl_object::Handle<'ctx>,
}

/// The `entries` of the generic function `name` that are applicable to
/// `arguments`, most specific first.
pub fn applicable_entries<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<Vec<ApplicableEntry<'ctx>>, ObjectError> {
    let precedence = argument_precedence(scope, runtime, name)?;
    let argument_words = arguments
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect::<Vec<_>>();
    let mut matches = Vec::new();
    for entry in entries.iter().copied() {
        let fields = dispatch_list_to_handles(scope, entry)?;
        let [specializers, _, function, _, qualifier_list, ..] = fields.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        let specializers = scope.get(*specializers).as_word();
        let (function, qualifier_list) = (*function, *qualifier_list);
        if let Some(specificity) =
            dispatch_method_match(scope.context_mut(), runtime, specializers, &argument_words)?
        {
            let entry = ApplicableEntry {
                fields,
                function,
                qualifier_list,
            };
            matches.push((specificity_in_order(specificity, &precedence)?, entry));
        }
    }
    matches.sort_by(|left, right| right.0.cmp(&left.0));
    Ok(matches.into_iter().map(|(_, entry)| entry).collect())
}

pub fn collect_applicable_methods<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    combination_kind: MethodCombination,
    order: ncl_object::Handle<'ctx>,
    applicable: Vec<ApplicableEntry<'ctx>>,
) -> Result<ApplicableMethods, ObjectError> {
    let around_qualifier = existing_or_intern(scope, runtime, "KEYWORD", "AROUND")?;
    let before_qualifier = existing_or_intern(scope, runtime, "KEYWORD", "BEFORE")?;
    let after_qualifier = existing_or_intern(scope, runtime, "KEYWORD", "AFTER")?;
    let mut groups = ApplicableMethods {
        before: Vec::new(),
        primary: Vec::new(),
        after: Vec::new(),
        around: Vec::new(),
    };
    for ApplicableEntry {
        function,
        qualifier_list,
        ..
    } in applicable
    {
        let function = scope.get(function).as_word();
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
    let most_specific_last = existing_or_intern(scope, runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
    if combination_kind != MethodCombination::Standard
        && scope.get(order).as_word() == scope.get(most_specific_last).as_word()
    {
        groups.primary.reverse();
    }
    Ok(groups)
}
