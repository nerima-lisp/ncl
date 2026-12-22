//! Evaluator tests for `WITH-HASH-TABLE-ITERATOR`.

use ncl_runtime::Runtime;

fn eval(source: &str) -> String {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    runtime.format_result(result)
}

#[test]
fn iterator_yields_every_entry_then_stays_exhausted() {
    assert_eq!(
        eval(
            "(let ((table (make-hash-table)) (seen nil))
               (setf (gethash 1 table) 10 (gethash 2 table) 20)
               (with-hash-table-iterator (next table)
                 (do ((entry (multiple-value-list (next)) (multiple-value-list (next))))
                     ((not (car entry)))
                   (push (+ (cadr entry) (caddr entry)) seen))
                 (list (sort seen (function <)) (multiple-value-list (next)))))"
        ),
        "((11 22) (NIL))"
    );
}

#[test]
fn iterator_on_an_empty_table_returns_false_at_once() {
    assert_eq!(
        eval(
            "(with-hash-table-iterator (next (make-hash-table)) (declare (optimize speed)) (next))"
        ),
        "NIL"
    );
}

#[test]
fn nested_iterators_keep_independent_state() {
    assert_eq!(
        eval(
            "(let ((a (make-hash-table)) (b (make-hash-table)))
               (setf (gethash 1 a) 2 (gethash 3 b) 4)
               (with-hash-table-iterator (x a)
                 (with-hash-table-iterator (y b)
                   (list (nth-value 1 (x)) (nth-value 2 (y)) (x) (y)))))"
        ),
        "(1 4 NIL NIL)"
    );
}

#[test]
fn iteration_allows_updating_and_removing_the_current_entry() {
    assert_eq!(
        eval(
            "(let ((table (make-hash-table)))
               (setf (gethash 1 table) 10 (gethash 2 table) 20)
               (with-hash-table-iterator (next table)
                 (do ((entry (multiple-value-list (next)) (multiple-value-list (next))))
                     ((not (car entry)))
                   (if (= (cadr entry) 1)
                       (remhash (cadr entry) table)
                       (setf (gethash (cadr entry) table) (+ (caddr entry) 1)))))
               (list (hash-table-count table) (gethash 2 table)))"
        ),
        "(1 21)"
    );
}
