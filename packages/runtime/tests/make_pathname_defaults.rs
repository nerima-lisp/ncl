//! Which components `MAKE-PATHNAME` fills in when they are not supplied.

use ncl_runtime::Runtime;

fn eval(source: &str) -> String {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    runtime.format_result(value)
}

#[test]
fn a_relative_directory_stays_relative_without_defaults() {
    assert_eq!(
        eval(r#"(namestring (make-pathname :directory '(:relative "a" "b")))"#),
        "\"a/b/\""
    );
    assert_eq!(
        eval(r#"(car (pathname-directory (make-pathname :directory '(:relative "a"))))"#),
        ":RELATIVE"
    );
}

#[test]
fn unsupplied_components_stay_empty_without_defaults() {
    assert_eq!(
        eval(
            r#"(let ((pathname (make-pathname :directory nil :name nil :type nil)))
                 (list (namestring pathname)
                       (pathname-directory pathname)
                       (pathname-name pathname)))"#
        ),
        "(\"\" NIL NIL)"
    );
    assert_eq!(eval(r#"(namestring (make-pathname :name "x"))"#), "\"x\"");
}

#[test]
fn supplied_defaults_still_fill_unsupplied_components() {
    assert_eq!(
        eval(r#"(namestring (make-pathname :name "y" :defaults "/d/x.lisp"))"#),
        "\"/d/y.lisp\""
    );
    assert_eq!(
        eval(r#"(namestring (make-pathname :directory '(:relative "a") :defaults ""))"#),
        "\"a/\""
    );
    assert_eq!(
        eval(r#"(namestring (make-pathname :defaults "x"))"#),
        "\"x\""
    );
    assert_eq!(
        eval(r#"(namestring (make-pathname :name nil :type nil :defaults "x"))"#),
        "\"\""
    );
}
