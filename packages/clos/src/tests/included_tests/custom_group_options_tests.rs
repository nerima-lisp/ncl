#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn method_group_selection_precedes_order_and_excludes_options_from_patterns() {
        // Selection is most-specific-first; the combination builder applies :ORDER later.
        // CLHS 7.6.6.4: :ORDER and :REQUIRED terminate the qualifier-pattern list.
        let _lock = TRACE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (runtime, mut context) = setup();
        register_trace_methods(&runtime, &mut context);
        let generic = define_test_generic(&runtime, &mut context);
        let integer = class_symbol(&runtime, &mut context, "INTEGER");
        let general = class_symbol(&runtime, &mut context, "T");
        let fast = scope_intern(&runtime, &mut context, "KEYWORD", "FAST");
        let slow = scope_intern(&runtime, &mut context, "KEYWORD", "SLOW");
        add_test_method(
            &runtime,
            &mut context,
            generic,
            integer,
            &[fast],
            "TRACE-SPECIFIC-TWO",
        )
        .expect("qualified method");
        add_test_method(
            &runtime,
            &mut context,
            generic,
            general,
            &[fast],
            "TRACE-GENERAL-THREE",
        )
        .expect("general fast method");
        add_test_method(
            &runtime,
            &mut context,
            generic,
            integer,
            &[slow],
            "TRACE-SPECIFIC-TWO",
        )
        .expect("unmatched method");

        let mut scope = ncl_object::Scope::new(&mut context);
        let group = scope
            .intern(&runtime, "NCL", "REQUIRED-FAST-METHODS")
            .expect("required fast method group symbol");
        let order = scope
            .intern(&runtime, "KEYWORD", "ORDER")
            .expect("order keyword");
        let last = scope
            .intern(&runtime, "KEYWORD", "MOST-SPECIFIC-LAST")
            .expect("most-specific-last keyword");
        let required = scope
            .intern(&runtime, "KEYWORD", "REQUIRED")
            .expect("required keyword");
        let fast_pattern =
            scope_list_from_words(&mut scope, &runtime, &[fast]).expect("fast qualifier pattern");
        let group_word = scope.get(group).as_word();
        let fast_word = scope.get(fast_pattern).as_word();
        let order_word = scope.get(order).as_word();
        let last_word = scope.get(last).as_word();
        let required_word = scope.get(required).as_word();
        let group_spec = scope_list_from_words(
            &mut scope,
            &runtime,
            &[
                group_word,
                fast_word,
                order_word,
                last_word,
                required_word,
                Word::TRUE,
            ],
        )
        .expect("required method group");
        let group_spec_word = scope.get(group_spec).as_word();
        let group_specs = scope_list_from_words(&mut scope, &runtime, &[group_spec_word])
            .expect("method group list");

        let groups = observed_custom_groups(&mut scope, &runtime, generic, group_specs)
            .expect("method groups");

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(groups[0][0].qualifiers, ["FAST"]);
        assert_eq!(groups[0][0].specializer, "INTEGER");
        assert_eq!(groups[0][1].specializer, "T");

        let generic_handle = scope.root(Local::from_word(generic));
        let registry =
            crate::method_registry(&mut scope, &runtime, generic_handle).expect("method registry");
        let entries =
            crate::dispatch_list_to_handles(&mut scope, registry).expect("method entries");
        let arguments = scope.root_many(&[Local::from_word(Word::fixnum(7))]);
        let mut caller = BuiltinFunctionCaller;
        let mut values = MultipleValues::new();
        let selection = crate::lib_dispatch_custom_groups::collect_custom_method_group_selection(
            &mut scope,
            &runtime,
            group_specs,
            &arguments,
            &entries,
            &mut caller,
            &mut values,
        )
        .expect("method group selection");
        assert_eq!(selection.unmatched_methods.len(), 1);
    }
}
