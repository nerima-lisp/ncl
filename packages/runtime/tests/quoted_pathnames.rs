//! Integration coverage for pathnames in quoted constants.
use ncl_runtime::Runtime;

#[test]
fn quoted_pathnames_resolve_once_inside_lists_and_vectors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn (defun cmp2-paths () (loop for e in '(#p\"foo\") collect e)) t)",
            "T",
        ),
        ("(pathnamep (car (cmp2-paths)))", "T"),
        ("(equal (namestring (car (cmp2-paths))) \"foo\")", "T"),
        ("(eq (car (cmp2-paths)) (car (cmp2-paths)))", "T"),
        ("(progn (defun cmp2-quoted () '(#p\"foo\")) t)", "T"),
        ("(eq (cmp2-quoted) (cmp2-quoted))", "T"),
        ("(progn (defun cmp2-vector () '#(#p\"bar\")) t)", "T"),
        ("(equal (namestring (aref (cmp2-vector) 0)) \"bar\")", "T"),
        (
            "(let ((v '#(#1=#p\"foo\" #1#))) (eq (aref v 0) (aref v 1)))",
            "T",
        ),
        (
            "(let ((x '#1=#p\"foo\") (v '#(#1#))) (eq x (aref v 0)))",
            "T",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
