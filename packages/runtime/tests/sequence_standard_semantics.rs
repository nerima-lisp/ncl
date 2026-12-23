//! Argument order, traversal extent, and structure sharing of sequence functions.

use ncl_runtime::Runtime;

fn assert_true(source: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    assert_eq!(runtime.format_result(value), "T", "{source}");
}

#[test]
fn set_operations_only_compare_across_their_two_lists() {
    // The test signals when it sees two elements of the same list, or the
    // second list's element first.
    let test = "(lambda (x y) (if (or (> x 3) (< y 4)) (error \"same list\") (eql x y)))";
    for (operator, expected) in [
        ("union", "'(1 2 3 4 5 6)"),
        ("intersection", "nil"),
        ("set-difference", "'(1 2 3)"),
        ("set-exclusive-or", "'(1 2 3 4 5 6)"),
    ] {
        assert_true(&format!(
            "(equal ({operator} (list 1 2 3) (list 4 5 6) :test #'{test}) {expected})"
        ));
        assert_true(&format!(
            "(equal ({operator} (list 1 2 3) (list 4 5 6) \
                     :test-not (lambda (x y) (not (funcall #'{test} x y)))) {expected})"
        ));
    }
}

#[test]
fn finding_stops_at_the_first_match() {
    let items = "'((c) (b a) (a b c) (a b) f)";
    for sequence in [items.to_owned(), format!("(coerce {items} 'vector)")] {
        assert_true(&format!("(equal (find 'a {sequence} :key #'car) '(a b c))"));
        assert_true(&format!("(eql (position 'a {sequence} :key #'car) 2)"));
        assert_true(&format!(
            "(equal (find-if (lambda (x) (eq x 'a)) {sequence} :key #'car) '(a b c))"
        ));
        assert_true(&format!(
            "(eql (position-if-not (lambda (x) (not (eq x 'a))) {sequence} :key #'car) 2)"
        ));
    }
    assert_true("(eql (position 'a '(f (a) (b)) :key #'car :from-end t) 1)");
}

#[test]
fn alist_substitution_passes_the_tree_element_first() {
    let alist = "'((1 . x) (5 . y) (10 . z))";
    for operator in ["sublis", "nsublis"] {
        let test = "(lambda (x y) (and (realp x) (realp y) (< x y)))";
        assert_true(&format!(
            "(equal ({operator} {alist} (list 0 3 8 20) :test {test}) '(x y z 20))"
        ));
        assert_true(&format!(
            "(equal ({operator} {alist} (list 0 3 8 20) \
                     :test-not (lambda (x y) (not (funcall {test} x y)))) '(x y z 20))"
        ));
    }
}

#[test]
fn adjoin_shares_the_original_list() {
    assert_true("(let ((x (list (list 'a)))) (eq (cdr (adjoin 'z x)) x))");
    assert_true("(let* ((x (list 1 2)) (y x)) (pushnew 0 x) (and (eq (cdr x) y) (eql (car x) 0)))");
    assert_true("(equal (adjoin 1 nil) '(1))");
    assert_true("(handler-case (progn (adjoin 1 (vector 2)) nil) (type-error () t))");
    assert_true("(handler-case (progn (adjoin 1 (cons 2 3)) nil) (type-error () t))");
}

#[test]
fn list_accessors_read_no_further_than_their_element() {
    assert_true("(eql (first (cons 1 2)) 1)");
    assert_true("(eql (second (list* 1 2 3)) 2)");
    assert_true("(eql (tenth (list* 1 2 3 4 5 6 7 8 9 10 11)) 10)");
    assert_true("(null (third (list 1 2)))");
    assert_true("(handler-case (progn (second (cons 1 2)) nil) (type-error () t))");
    assert_true("(handler-case (progn (third (cons 1 2)) nil) (type-error () t))");
}
