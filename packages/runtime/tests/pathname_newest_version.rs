//! The version `:NEWEST` of a physical pathname is equivalent to no version.
use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn the_newest_version_is_the_same_as_no_version() {
    assert_results(&[
        (
            "(equal (make-pathname :name \"a\" :version :newest) (make-pathname :name \"a\"))",
            "T",
        ),
        (
            "(equal (merge-pathnames #p\"a.b\") (pathname (namestring (merge-pathnames #p\"a.b\"))))",
            "T",
        ),
        (
            "(= (sxhash (make-pathname :name \"a\" :version :newest)) (sxhash (make-pathname :name \"a\")))",
            "T",
        ),
        (
            "(let ((table (make-hash-table :test 'equal)))
               (setf (gethash (make-pathname :name \"a\" :version :newest) table) 1)
               (gethash (make-pathname :name \"a\") table))",
            "1",
        ),
        (
            "(pathname-version (make-pathname :name \"a\" :version :newest))",
            ":NEWEST",
        ),
    ]);
}

#[test]
fn other_versions_stay_distinct() {
    assert_results(&[(
        "(mapcar (lambda (version)
                   (equal (make-pathname :name \"a\" :version version) (make-pathname :name \"a\")))
                 '(:wild :unspecific 1))",
        "(NIL NIL NIL)",
    )]);
}
