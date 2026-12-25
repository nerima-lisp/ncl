//! Processing a user's forms leaves the symbols of `COMMON-LISP` alone, so that
//! package conflicts with no name the user chose (CLHS 11.1.1.2.5, 11.1.2.1).

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Evaluate `forms` in order and return the printed value of the last one.
fn last_value(forms: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut printed = String::new();
    for form in forms {
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        printed = runtime.format_result(value);
    }
    Ok(printed)
}

#[test]
fn a_call_of_an_undefined_function_adds_no_symbol() -> TestResult {
    for call in [
        "(defun call-it () (undefined-helper 1))",
        "(compile nil '(lambda () (undefined-helper 1 :key 2)))",
        "(handler-case (undefined-helper) (undefined-function () nil))",
    ] {
        let found = last_value(&[call, "(find-symbol \"UNDEFINED-HELPER\" \"COMMON-LISP\")"])?;
        assert_eq!(found, "NIL", "{call}");
    }
    Ok(())
}

#[test]
fn a_package_uses_common_lisp_and_another_that_exports_a_called_name() -> TestResult {
    let used = last_value(&[
        "(defun call-it () (undefined-helper 1))",
        "(make-package \"HELPERS\" :use '())",
        "(export (intern \"UNDEFINED-HELPER\" \"HELPERS\") \"HELPERS\")",
        "(make-package \"CLIENT\" :use '())",
        "(use-package :cl \"CLIENT\")",
        "(use-package \"HELPERS\" \"CLIENT\")",
        "(mapcar #'package-name (package-use-list \"CLIENT\"))",
    ])?;
    assert!(
        used.contains("HELPERS") && used.contains("COMMON-LISP"),
        "{used}"
    );
    Ok(())
}

#[test]
fn a_package_that_imported_a_called_function_uses_common_lisp() -> TestResult {
    let used = last_value(&[
        "(defun outer () (inner 1))",
        "(defun inner (x) x)",
        "(make-package \"CLIENT\" :use '())",
        "(import '(outer inner) \"CLIENT\")",
        "(use-package :cl \"CLIENT\")",
    ])?;
    assert_eq!(used, "T");
    Ok(())
}

#[test]
fn a_long_form_defsetf_adds_no_symbol() -> TestResult {
    let added = last_value(&[
        "(defun externals () (let ((all '())) (do-external-symbols (s :cl all) (push s all))))",
        "(defvar *before* (externals))",
        "(defsetf place (object &optional index) (store) (list 'store object index store))",
        "(set-difference (externals) *before*)",
    ])?;
    assert_eq!(added, "NIL");
    Ok(())
}

#[test]
fn a_package_uses_common_lisp_and_another_that_exports_an_ampersand_name() -> TestResult {
    let used = last_value(&[
        "(defsetf place (object) (store) (list 'store object store))",
        "(make-package \"MACROS\" :use '())",
        "(export (intern \"&MACRO\" \"MACROS\") \"MACROS\")",
        "(make-package \"CLIENT\" :use '())",
        "(use-package :cl \"CLIENT\")",
        "(use-package \"MACROS\" \"CLIENT\")",
    ])?;
    assert_eq!(used, "T");
    Ok(())
}
