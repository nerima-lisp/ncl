//! End-to-end tests for Common Lisp package aliases and DEFPACKAGE use lists.

use std::process::Command;

fn ncl() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ncl"))
}

#[test]
fn common_lisp_alias_and_defpackage_use_are_unique() {
    let output = ncl()
        .args([
            "--eval",
            "(progn (defpackage \"NCL-DEFPKG4-HASH\" (:use #:cl)) (defpackage \"NCL-DEFPKG4-STRING\" (:use \"CL\")) (if (and (eq (find-package \"CL\") (find-package \"COMMON-LISP\")) (find (find-package \"COMMON-LISP\") (package-use-list (find-package \"NCL-DEFPKG4-HASH\"))) (find (find-package \"COMMON-LISP\") (package-use-list (find-package \"NCL-DEFPKG4-STRING\")))) t nil))",
        ])
        .output()
        .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "T");
}

#[test]
fn defpackage_imports_and_interns_symbols_through_the_cli() {
    let output = ncl()
        .args([
            "--eval",
            "(progn (defpackage \"NCL-DEFPKG4-SOURCE\" (:use #:cl)) (intern \"IMPORTED\" \"NCL-DEFPKG4-SOURCE\") (intern \"SHADOWED\" \"NCL-DEFPKG4-SOURCE\") (defpackage \"NCL-DEFPKG4-TARGET\" (:use #:cl) (:import-from \"NCL-DEFPKG4-SOURCE\" \"IMPORTED\") (:shadowing-import-from \"NCL-DEFPKG4-SOURCE\" \"SHADOWED\") (:intern \"LOCAL\") (:documentation \"target\") (:size 32)) (if (and (eq (find-symbol \"IMPORTED\" \"NCL-DEFPKG4-SOURCE\") (find-symbol \"IMPORTED\" \"NCL-DEFPKG4-TARGET\")) (eq (find-symbol \"SHADOWED\" \"NCL-DEFPKG4-SOURCE\") (find-symbol \"SHADOWED\" \"NCL-DEFPKG4-TARGET\")) (find-symbol \"LOCAL\" \"NCL-DEFPKG4-TARGET\")) t nil))",
        ])
        .output()
        .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "T");
}

fn eval_defpackage(source: &str) -> String {
    let output = ncl()
        .args(["--eval", source])
        .output()
        .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn defpackage_shadowing_import_resolves_a_conflict_between_used_packages() {
    // DS1 and DS2 each export their own A; `:use` of both conflicts unless the
    // `:shadowing-import-from` clause runs first.
    assert_eq!(
        eval_defpackage(
            "(progn (defpackage \"NCL-DEFPKG4-DS1\" (:export \"A\")) (defpackage \"NCL-DEFPKG4-DS2\" (:export \"A\")) (defpackage \"NCL-DEFPKG4-DS3\" (:use \"NCL-DEFPKG4-DS1\" \"NCL-DEFPKG4-DS2\") (:shadowing-import-from \"NCL-DEFPKG4-DS1\" \"A\")) (list (eq (find-symbol \"A\" \"NCL-DEFPKG4-DS3\") (find-symbol \"A\" \"NCL-DEFPKG4-DS1\")) (not (eq (find-symbol \"A\" \"NCL-DEFPKG4-DS3\") (find-symbol \"A\" \"NCL-DEFPKG4-DS2\"))) (length (package-shadowing-symbols \"NCL-DEFPKG4-DS3\"))))"
        ),
        "(T T 1)"
    );
}

#[test]
fn defpackage_shadow_hides_a_name_exported_by_a_used_package() {
    assert_eq!(
        eval_defpackage(
            "(progn (defpackage \"NCL-DEFPKG4-SH1\" (:export \"B\")) (defpackage \"NCL-DEFPKG4-SH2\" (:use \"NCL-DEFPKG4-SH1\") (:shadow \"B\")) (multiple-value-bind (symbol status) (find-symbol \"B\" \"NCL-DEFPKG4-SH2\") (list (not (eq symbol (find-symbol \"B\" \"NCL-DEFPKG4-SH1\"))) status)))"
        ),
        "(T :INTERNAL)"
    );
}

fn thousand_names() -> String {
    (0..1000)
        .map(|index| format!("\"N{index}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn defpackage_exports_a_thousand_names() {
    let names = thousand_names();
    assert_eq!(
        eval_defpackage(&format!(
            "(progn (defpackage \"NCL-DEFPKG4-MANY\" (:use) (:export {names})) (let ((count 0)) (do-external-symbols (symbol \"NCL-DEFPKG4-MANY\") (incf count)) count))"
        )),
        "1000"
    );
}

#[test]
fn defpackage_imports_a_thousand_names() {
    let names = thousand_names();
    assert_eq!(
        eval_defpackage(&format!(
            "(progn (defpackage \"NCL-DEFPKG4-FROM\" (:use) (:export {names})) (defpackage \"NCL-DEFPKG4-INTO\" (:use) (:import-from \"NCL-DEFPKG4-FROM\" {names})) (let ((count 0)) (do-symbols (symbol \"NCL-DEFPKG4-INTO\") (when (eq (symbol-package symbol) (find-package \"NCL-DEFPKG4-FROM\")) (incf count))) count))"
        )),
        "1000"
    );
}
