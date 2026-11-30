#[cfg(test)]
mod tests {
use super::super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static QUALIFIER_PREDICATE_CALLS: AtomicUsize = AtomicUsize::new(0);

fn failing_qualifier_predicate(
    _context: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ncl_object::ObjectError> {
    let _ = args.required(0)?;
    QUALIFIER_PREDICATE_CALLS.fetch_add(1, Ordering::Relaxed);
    Err(ncl_object::ObjectError::TypeError)
}

fn register_failing_qualifier_predicate(runtime: &Runtime, context: &mut ThreadContext) {
    let implementation = BuiltinImplementation::direct(
        Builtin {
            lambda_list: LambdaList::fixed(&[TRACE_ARGUMENT]),
            convention: BuiltinConvention::Direct(Arity::exact(1)),
        },
        failing_qualifier_predicate,
    );
    runtime
        .register_builtin(
            context,
            BuiltinIdentifier::new(
                BuiltinPackage::NclTest,
                BuiltinName::new("FAILING-QUALIFIER-P"),
            ),
            implementation,
        )
        .expect("qualifier predicate");
}

#[test]
fn custom_method_group_propagates_qualifier_predicate_errors() {
    // CLHS 7.6.6.4 allows a function name as a qualifier pattern.
    let _lock = TRACE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (runtime, mut context) = setup();
    register_trace_methods(&runtime, &mut context);
    register_failing_qualifier_predicate(&runtime, &mut context);
    let generic = define_test_generic(&runtime, &mut context);
    let integer = class_symbol(&runtime, &mut context, "INTEGER");
    let fast = scope_intern(&runtime, &mut context, "KEYWORD", "FAST");
    add_test_method(
        &runtime,
        &mut context,
        generic,
        integer,
        &[fast],
        "TRACE-SPECIFIC-TWO",
    )
    .expect("qualified method");

    let mut scope = ncl_object::Scope::new(&mut context);
    let group = scope
        .intern(&runtime, "NCL", "PREDICATE-METHODS")
        .expect("predicate method group symbol");
    let predicate = scope
        .intern(&runtime, "NCL-TEST", "FAILING-QUALIFIER-P")
        .expect("qualifier predicate symbol");
    let group_word = scope.get(group).as_word();
    let predicate_word = scope.get(predicate).as_word();
    let spec = scope_list_from_words(&mut scope, &runtime, &[group_word, predicate_word])
        .expect("predicate method group");
    let spec_word = scope.get(spec).as_word();
    let specs = scope_list_from_words(&mut scope, &runtime, &[spec_word])
        .expect("method group list");

    QUALIFIER_PREDICATE_CALLS.store(0, Ordering::Relaxed);
    let result = observed_custom_groups(&mut scope, &runtime, generic, specs);

    assert!(matches!(result, Err(ncl_object::ObjectError::TypeError)));
    assert_eq!(QUALIFIER_PREDICATE_CALLS.load(Ordering::Relaxed), 1);
}

#[test]
fn custom_method_group_accepts_equal_specializers_with_distinct_qualifiers() {
    // CLHS 7.6.6.1.2 leaves the order of equal-specializer, distinct-qualifier
    // methods to the method combination; a predicate group admits both.
    let _lock = TRACE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (runtime, mut context) = setup();
    register_trace_methods(&runtime, &mut context);
    let generic = define_test_generic(&runtime, &mut context);
    let integer = class_symbol(&runtime, &mut context, "INTEGER");
    let left = scope_intern(&runtime, &mut context, "KEYWORD", "LEFT");
    let right = scope_intern(&runtime, &mut context, "KEYWORD", "RIGHT");
    add_test_method(
        &runtime,
        &mut context,
        generic,
        integer,
        &[left],
        "TRACE-LIST-ONE",
    )
    .expect("left method");
    add_test_method(
        &runtime,
        &mut context,
        generic,
        integer,
        &[right],
        "TRACE-LIST-TWO",
    )
    .expect("right method");

    let mut scope = ncl_object::Scope::new(&mut context);
    let group = scope
        .intern(&runtime, "NCL", "ORDER-SENSITIVE-METHODS")
        .expect("method group symbol");
    let wildcard = scope
        .intern(&runtime, COMMON_LISP, "*")
        .expect("qualifier wildcard");
    let group_word = scope.get(group).as_word();
    let wildcard_word = scope.get(wildcard).as_word();
    let spec = scope_list_from_words(&mut scope, &runtime, &[group_word, wildcard_word])
        .expect("all-methods group");
    let spec_word = scope.get(spec).as_word();
    let specs = scope_list_from_words(&mut scope, &runtime, &[spec_word])
        .expect("method group list");

    let groups = observed_custom_groups(&mut scope, &runtime, generic, specs)
        .expect("equal specializers with distinct qualifiers in one group");
    assert_eq!(groups.len(), 1);
    let mut qualifiers = groups[0]
        .iter()
        .map(|method| method.qualifiers.join(" "))
        .collect::<Vec<_>>();
    qualifiers.sort();
    assert_eq!(qualifiers, vec!["LEFT", "RIGHT"]);
}

#[test]
fn custom_method_group_accepts_equal_specializers_in_distinct_roles() {
    let _lock = TRACE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (runtime, mut context) = setup();
    register_trace_methods(&runtime, &mut context);
    let generic = define_test_generic(&runtime, &mut context);
    let integer = class_symbol(&runtime, &mut context, "INTEGER");
    let left = scope_intern(&runtime, &mut context, "KEYWORD", "LEFT");
    let right = scope_intern(&runtime, &mut context, "KEYWORD", "RIGHT");
    add_test_method(&runtime, &mut context, generic, integer, &[left], "TRACE-LIST-ONE")
        .expect("left method");
    add_test_method(&runtime, &mut context, generic, integer, &[right], "TRACE-LIST-TWO")
        .expect("right method");

    let mut scope = ncl_object::Scope::new(&mut context);
    let left_group = scope
        .intern(&runtime, "NCL", "LEFT-METHODS")
        .expect("left method group symbol");
    let right_group = scope
        .intern(&runtime, "NCL", "RIGHT-METHODS")
        .expect("right method group symbol");
    let left_pattern = scope_list_from_words(&mut scope, &runtime, &[left])
        .expect("left qualifier pattern");
    let right_pattern = scope_list_from_words(&mut scope, &runtime, &[right])
        .expect("right qualifier pattern");
    let left_group_word = scope.get(left_group).as_word();
    let right_group_word = scope.get(right_group).as_word();
    let left_pattern_word = scope.get(left_pattern).as_word();
    let right_pattern_word = scope.get(right_pattern).as_word();
    let left_spec = scope_list_from_words(
        &mut scope,
        &runtime,
        &[left_group_word, left_pattern_word],
    )
    .expect("left group specifier");
    let right_spec = scope_list_from_words(
        &mut scope,
        &runtime,
        &[right_group_word, right_pattern_word],
    )
    .expect("right group specifier");
    let left_spec_word = scope.get(left_spec).as_word();
    let right_spec_word = scope.get(right_spec).as_word();
    let specs = scope_list_from_words(
        &mut scope,
        &runtime,
        &[left_spec_word, right_spec_word],
    )
    .expect("method group specifiers");

    let groups = observed_custom_groups(&mut scope, &runtime, generic, specs)
        .expect("distinct method roles");
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|group| group.len() == 1));
    assert_eq!(groups[0][0].qualifiers.join(" "), "LEFT");
    assert_eq!(groups[1][0].qualifiers.join(" "), "RIGHT");
}
}
