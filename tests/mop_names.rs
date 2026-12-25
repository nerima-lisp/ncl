//! `NCL-MOP` names without a definition signal an error when used.

use std::process::Command;

fn assert_prints(source: &str, expected: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", source])
        .output()
        .unwrap_or_else(|error| panic!("failed to run {source}: {error}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{source}: {stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "{source}"
    );
}

#[test]
fn every_external_name_is_defined_or_signals_undefined_function() {
    assert_prints(
        r#"(let ((total 0) (defined 0) (undefined 0))
             (do-external-symbols (name "NCL-MOP")
               (incf total)
               (if (fboundp name)
                   (incf defined)
                   (handler-case (funcall name)
                     (undefined-function (condition)
                       (when (eq (cell-error-name condition) name)
                         (incf undefined))))))
             (list total defined undefined))"#,
        "(83 11 72)",
    );
}

#[test]
fn defpackage_imports_names_without_definitions() {
    assert_prints(
        "(progn \
           (defpackage #:mop-user (:use #:common-lisp) \
             (:import-from #:ncl-mop #:metaobject #:eql-specializer #:finalize-inheritance #:class-slots) \
             (:export #:metaobject #:finalize-inheritance #:class-slots)) \
           (handler-case (funcall (find-symbol \"FINALIZE-INHERITANCE\" \"MOP-USER\") \
                                  (find-class 'integer)) \
             (undefined-function () :undefined)))",
        ":UNDEFINED",
    );
}

#[test]
fn missing_metaobject_classes_signal_an_error() {
    for form in [
        "(find-class 'ncl-mop:metaobject)",
        "(defclass probe (ncl-mop:standard-direct-slot-definition) ())",
    ] {
        assert_prints(
            &format!("(handler-case (progn (eval '{form}) :returned) (error () :rejected))"),
            ":REJECTED",
        );
    }
}
