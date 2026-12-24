//! `EQUAL`, `EQUALP`, `SXHASH`, and hash tables compare pathnames by component.
use ncl_runtime::Runtime;

#[test]
fn pathnames_with_the_same_components_are_equal() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(eq (pathname \"a/b.c\") (pathname \"a/b.c\"))", "NIL"),
        ("(equal (pathname \"a/b.c\") (pathname \"a/b.c\"))", "T"),
        ("(equalp (pathname \"a/b.c\") (pathname \"a/b.c\"))", "T"),
        ("(equal (list 1 #p\"a\") (list 1 (pathname \"a\")))", "T"),
        ("(equal (pathname \"a\") (pathname \"b\"))", "NIL"),
        ("(equalp (pathname \"a\") (pathname \"A\"))", "NIL"),
        ("(equal (pathname \"a\") \"a\")", "NIL"),
        (
            "(equal (make-pathname :name \"a\" :version 1) (make-pathname :name \"a\" :version 2))",
            "NIL",
        ),
        (
            "(progn (setf (logical-pathname-translations \"EQHOST\") nil)
                    (list (equal (logical-pathname \"eqhost:a.b\") (logical-pathname \"EQHOST:A.B\"))
                          (equal (logical-pathname \"eqhost:a.b\") (logical-pathname \"eqhost:a.c\"))))",
            "(T NIL)",
        ),
        (
            "(let ((table (make-hash-table :test 'equal)))
               (setf (gethash (pathname \"a\") table) 1)
               (setf (gethash (pathname \"a\") table) 2)
               (list (gethash (pathname \"a\") table) (hash-table-count table)))",
            "(2 1)",
        ),
        ("(= (sxhash (pathname \"a\")) (sxhash (pathname \"a\")))", "T"),
        ("(= (sxhash (pathname \"a\")) (sxhash (pathname \"b\")))", "NIL"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn other_instances_are_compared_by_identity() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn (defclass eq-point () ((x :initarg :x))) (equal (make-instance 'eq-point :x 1) (make-instance 'eq-point :x 1)))",
            "NIL",
        ),
        (
            "(let ((point (make-instance 'eq-point :x 1))) (list (equal point point) (equalp point (make-instance 'eq-point :x 1))))",
            "(T NIL)",
        ),
        (
            "(= (sxhash (make-instance 'eq-point :x 1)) (sxhash (make-instance 'eq-point :x 2)))",
            "T",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
