use super::dispatch_cache_tests::{
    call, class_named, define, define_qualified, setup, stored_entries,
};
use super::*;

const TOP_METHOD: &str = "%CLOS-NEXT-METHOD-P";

/// Gives the generic function of these tests the `AND` combination, whose
/// methods run in `order`, before its methods are defined.
fn use_and_combination(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    order: &str,
) -> Result<(), ObjectError> {
    let names = [
        ("NCL", "CACHED"),
        ("NCL", METHOD_COMBINATION_KEY_NAME),
        (COMMON_LISP, "AND"),
        ("KEYWORD", order),
        (COMMON_LISP, "NIL"),
    ];
    let [name, key, and, order, nil] = intern_names(scope, runtime, names)?;
    let encoded = make_form(scope, runtime, &[and, order, nil])?;
    set_symbol_plist_property(scope, runtime, name, key, encoded)
}

fn add_property(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    symbol: (&str, &str),
    key: &str,
) -> Result<(), ObjectError> {
    let [symbol, key] = intern_names(scope, runtime, [symbol, ("NCL", key)])?;
    set_symbol_plist_property(scope, runtime, symbol, key, key)
}

#[test]
fn a_repeated_call_keeps_the_and_combination_until_it_changes() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let integer = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let methods = [
        (Some("AND"), integer, "CLASS-OF"),
        (Some("AND"), top, TOP_METHOD),
    ];
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    let seven = [Word::fixnum(7)];
    for (order, expected) in [
        ("MOST-SPECIFIC-FIRST", Word::TRUE),
        ("MOST-SPECIFIC-LAST", integer_class),
    ] {
        use_and_combination(&mut scope, &runtime, order)?;
        let name = define_qualified(&mut scope, &runtime, &["X"], &methods)?;
        for _ in 0..2 {
            assert_eq!(call(&mut scope, &runtime, name, &seven)?, expected);
            assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
        }
        assert_eq!(call(&mut scope, &runtime, name, &[Word::NIL])?, Word::NIL);
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(2));
    }

    // The combination of the generic function changes, but not its methods.
    let name = scope.intern(&runtime, "NCL", "CACHED")?;
    use_and_combination(&mut scope, &runtime, "MOST-SPECIFIC-FIRST")?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    assert_eq!(call(&mut scope, &runtime, name, &seven)?, Word::TRUE);

    let name = define_qualified(&mut scope, &runtime, &["X"], &methods[..1])?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    assert_eq!(call(&mut scope, &runtime, name, &seven)?, integer_class);
    Ok(())
}

#[test]
fn a_program_definition_of_a_standard_combination_is_not_stored() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let methods = [(Some("AND"), top, TOP_METHOD)];
    use_and_combination(&mut scope, &runtime, "MOST-SPECIFIC-FIRST")?;
    let name = define_qualified(&mut scope, &runtime, &["X"], &methods)?;
    let seven = [Word::fixnum(7)];
    assert_eq!(call(&mut scope, &runtime, name, &seven)?, Word::TRUE);
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));

    // `(define-method-combination and :operator list)`.
    let names = [
        (COMMON_LISP, "AND"),
        ("NCL", SHORT_METHOD_COMBINATION_KEY_NAME),
        (COMMON_LISP, "%ARGUMENT-COUNT"),
        (COMMON_LISP, "NIL"),
    ];
    let [and, key, operator, nil] = intern_names(&mut scope, &runtime, names)?;
    let descriptor = make_form(&mut scope, &runtime, &[operator, nil])?;
    set_symbol_plist_property(&mut scope, &runtime, and, key, descriptor)?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    for _ in 0..2 {
        let result = call(&mut scope, &runtime, name, &seven)?;
        assert_eq!(result, Word::fixnum(1));
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    }
    Ok(())
}

#[test]
fn another_property_keeps_the_stored_methods() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let integer = scope.intern(&runtime, COMMON_LISP, "INTEGER")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let name = define(&mut scope, &runtime, &["X"], &[(integer, "CLASS-OF")])?;
    let integer_class = class_named(&mut scope, &runtime, "INTEGER")?;
    let seven = [Word::fixnum(7)];
    for key in ["FIRST-USER-KEY", "SECOND-USER-KEY"] {
        assert_eq!(call(&mut scope, &runtime, name, &seven)?, integer_class);
        add_property(&mut scope, &runtime, ("NCL", "CACHED"), key)?;
        for _ in 0..2 {
            assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
        }
    }

    // A property that was absent, and one that was there, make the cache stale.
    add_property(
        &mut scope,
        &runtime,
        ("NCL", "CACHED"),
        ARGUMENT_PRECEDENCE_KEY_NAME,
    )?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    let name = define(&mut scope, &runtime, &["X"], &[(top, TOP_METHOD)])?;
    let precedence = scope.intern(&runtime, "NCL", ARGUMENT_PRECEDENCE_KEY_NAME)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    set_symbol_plist_property(&mut scope, &runtime, name, precedence, nil)?;
    assert_eq!(call(&mut scope, &runtime, name, &seven)?, Word::TRUE);
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    let parameters = ["X", "Y"].map(|parameter| ("NCL", parameter));
    let parameters = intern_names(&mut scope, &runtime, parameters)?;
    let parameters = make_form(&mut scope, &runtime, &parameters)?;
    set_generic_lambda_list(&mut scope, &runtime, name, parameters)?;
    assert_eq!(stored_entries(&mut scope, &runtime, name)?, None);
    assert!(call(&mut scope, &runtime, name, &seven).is_err());
    assert!(scope.context_mut().take_pending_lisp_error().is_some());
    Ok(())
}

/// `(setf (get 'cached 'table) (make-array 40 :initial-element 'table))`.
#[test]
fn a_vector_among_the_properties_is_not_a_cache() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let table = scope.intern(&runtime, "NCL", "TABLE")?;
    let name = define(&mut scope, &runtime, &["X"], &[(top, TOP_METHOD)])?;
    let elements = [scope.get(table).as_word(); 40];
    let elements = root_words(&mut scope, &elements);
    let vector = scope.make_simple_vector(&runtime, &elements)?;
    set_symbol_plist_property(&mut scope, &runtime, name, table, vector)?;
    for _ in 0..2 {
        let result = call(&mut scope, &runtime, name, &[Word::fixnum(7)])?;
        assert_eq!(result, Word::TRUE);
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    }
    Ok(())
}

#[test]
fn stored_calls_survive_collections() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let string = scope.intern(&runtime, COMMON_LISP, "STRING")?;
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let text = scope.make_string(&runtime, &['a'])?;
    // A string has no `direct_selector`, and the last case has a core vector.
    let cases: [&[(Option<&str>, ncl_object::Handle<'_>, &str)]; 3] = [
        &[(None, string, "CLASS-OF")],
        &[(None, string, "CLASS-OF"), (None, top, TOP_METHOD)],
        &[
            (Some("BEFORE"), top, TOP_METHOD),
            (None, string, "CLASS-OF"),
            (Some("AFTER"), string, TOP_METHOD),
            (Some("AFTER"), top, TOP_METHOD),
        ],
    ];
    for methods in cases {
        let name = define_qualified(&mut scope, &runtime, &["X"], methods)?;
        let word = scope.get(text).as_word();
        let expected = call(&mut scope, &runtime, name, &[word])?;
        let expected = scope.root::<Word>(Local::from_word(expected));
        scope.context_mut().set_gc_stress(true);
        for _ in 0..3 {
            scope.collect(true)?;
            let word = scope.get(text).as_word();
            let result = call(&mut scope, &runtime, name, &[word])?;
            assert_eq!(result, scope.get(expected).as_word());
        }
        scope.context_mut().set_gc_stress(false);
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    }
    Ok(())
}

#[test]
fn stored_cache_after_other_properties_survives_collection() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let name = define(&mut scope, &runtime, &["X"], &[(top, TOP_METHOD)])?;
    assert_eq!(call(&mut scope, &runtime, name, &[Word::fixnum(7)])?, Word::TRUE);
    add_property(&mut scope, &runtime, ("NCL", "CACHED"), "FIRST-USER-KEY")?;
    add_property(&mut scope, &runtime, ("NCL", "CACHED"), "SECOND-USER-KEY")?;
    scope.context_mut().set_gc_stress(true);
    scope.context_mut().set_strict_forwarding(true);
    for _ in 0..3 {
        scope.collect(true)?;
        assert_eq!(call(&mut scope, &runtime, name, &[Word::fixnum(7)])?, Word::TRUE);
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(1));
    }
    Ok(())
}

#[test]
fn an_eql_value_matches_only_the_same_kind_of_object() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut scope = Scope::new(&mut ctx);
    let top = scope.intern(&runtime, COMMON_LISP, "T")?;
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let text = scope.make_string(&runtime, &['a'])?;
    let specializer = make_form(&mut scope, &runtime, &[eql, text])?;
    let methods = [(specializer, "%ARGUMENT-COUNT"), (top, TOP_METHOD)];
    let name = define(&mut scope, &runtime, &["X"], &methods)?;
    let same_text = scope.make_string(&runtime, &['a'])?;
    let list = make_form(&mut scope, &runtime, &[text])?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let cases = [
        (text, Word::fixnum(1)),
        (same_text, Word::TRUE),
        (list, Word::TRUE),
        (nil, Word::NIL),
    ];
    for _ in 0..2 {
        for (argument, expected) in cases {
            let argument = scope.get(argument).as_word();
            assert_eq!(call(&mut scope, &runtime, name, &[argument])?, expected);
        }
        assert_eq!(stored_entries(&mut scope, &runtime, name)?, Some(4));
    }
    Ok(())
}
