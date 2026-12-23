//! Strings that are not simple are strings and string designators.

use ncl_runtime::Runtime;

/// Each representation of the two characters "AB".
const REPRESENTATIONS: [&str; 5] = [
    r#"(make-array 4 :element-type 'character :initial-contents "ABZZ" :fill-pointer 2)"#,
    r#"(make-array 2 :element-type 'character :initial-contents "AB" :adjustable t)"#,
    r#"(make-array 2 :element-type 'base-char :initial-contents "AB")"#,
    r#"(make-array 2 :element-type 'character :displaced-to (make-array 4 :element-type 'character :initial-contents "XABY") :displaced-index-offset 1)"#,
    r#"(make-array 2 :element-type 'base-char :displaced-to (make-array 4 :element-type 'base-char :initial-contents "XABY") :displaced-index-offset 1)"#,
];

fn failing(forms: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    forms
        .into_iter()
        .filter_map(|form| match runtime.eval(&form) {
            Ok(value) => {
                let value = runtime.format_result(value);
                (value != "T").then(|| format!("{form} => {value}"))
            }
            Err(error) => Some(format!("{form} !! {error}")),
        })
        .collect()
}

#[test]
fn every_string_representation_is_accepted() {
    let checks = [
        "(stringp s)",
        "(typep s 'string)",
        r#"(string= s "AB")"#,
        "(eq (string s) s)",
        r#"(string= (string-downcase s) "ab")"#,
        r"(eql (char s 1) #\B)",
        r#"(string= (string-trim s "ABcAB") "c")"#,
        r#"(progn (make-package s :use nil) (prog1 (string= (package-name (find-package s)) "AB") (delete-package s)))"#,
        r#"(progn (make-package "NSS-HOST" :nicknames (list s) :use nil) (prog1 (string= (package-name (find-package "AB")) "NSS-HOST") (delete-package "AB")))"#,
        r#"(progn (intern s "CL-USER") (string= (symbol-name (find-symbol s "CL-USER")) "AB"))"#,
        r#"(every (lambda (symbol) (string= (symbol-name symbol) "AB")) (find-all-symbols s))"#,
        r#"(string= (symbol-name (make-symbol s)) "AB")"#,
        r#"(string= (subseq (symbol-name (gensym s)) 0 2) "AB")"#,
        r#"(with-input-from-string (in s) (string= (read-line in) "AB"))"#,
        r#"(string= (with-output-to-string (*standard-output*) (write-string s)) "AB")"#,
        r#"(string= (with-output-to-string (*standard-output*) (write-line s)) (concatenate 'string "AB" (string #\Newline)))"#,
    ];
    let forms = REPRESENTATIONS.iter().flat_map(|representation| {
        checks
            .iter()
            .map(move |check| format!("(let ((s {representation})) {check})"))
    });
    let failures = failing(forms);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn non_simple_strings_can_be_mutated_in_place() {
    let failures = failing(
        [
            r#"(let ((s (make-array 2 :element-type 'character :initial-contents "ab" :adjustable t))) (setf (char s 0) #\z) (string= s "zb"))"#,
            r#"(let ((s (make-array 2 :element-type 'base-char :initial-contents "ab"))) (nstring-upcase s) (string= s "AB"))"#,
            "(not (simple-string-p (make-array 1 :element-type 'character :adjustable t)))",
        ]
        .map(str::to_owned),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn characters_designate_package_and_symbol_names() {
    let failures = failing(
        [
            r#"(progn (make-package #\Q :use nil) (string= (package-name (find-package #\Q)) "Q"))"#,
            r#"(progn (intern #\Y "Q") (string= (symbol-name (find-symbol #\Y "Q")) "Y"))"#,
            r#"(let ((*package* *package*)) (in-package #\Q) (string= (package-name *package*) "Q"))"#,
            r#"(progn (defpackage "NSS-DEF" (:use) (:nicknames #\W)) (string= (package-name (find-package "W")) "NSS-DEF"))"#,
        ]
        .map(str::to_owned),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn name_conflicts_signal_package_error() {
    let failures = failing(
        [
            r#"(progn (make-package "NSS-USED" :use nil) (make-package "NSS-USER" :use '("NSS-USED")) (export (intern "X" "NSS-USER") "NSS-USER") (handler-case (progn (export (intern "X" "NSS-USED") "NSS-USED") nil) (package-error () t)))"#,
            r#"(progn (make-package "NSS-BARE" :use nil) (handler-case (progn (unexport 'a "NSS-BARE") nil) (package-error () t)))"#,
            r#"(progn (make-package "NSS-LIB" :use nil) (make-package "NSS-APP" :use '("NSS-LIB")) (export (intern "Z" "NSS-LIB") "NSS-LIB") (make-package "NSS-OWN" :use nil) (let ((own (intern "Z" "NSS-OWN"))) (shadowing-import own "NSS-APP") (eq (find-symbol "Z" "NSS-APP") own)))"#,
            r#"(progn (make-package "NSS-KEPT" :use nil) (make-package "NSS-KEEPER" :use '("NSS-KEPT")) (shadow '("Y" "W") "NSS-KEEPER") (export (intern "Y" "NSS-KEPT") "NSS-KEPT") (not (eq (find-symbol "Y" "NSS-KEEPER") (find-symbol "Y" "NSS-KEPT"))))"#,
        ]
        .map(str::to_owned),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_package_options_signal_program_error() {
    let failures = failing(
        [
            r#"(make-package "NSS-KEY" 1 2)"#,
            r#"(defpackage "NSS-H" (:use) (:size 10) (:size 20))"#,
            r#"(defpackage "NSS-H" (:use) (:documentation "a") (:documentation "b"))"#,
            r#"(defpackage "NSS-H" (:use) (:shadow "A") (:import-from "CL" "A"))"#,
            r#"(defpackage "NSS-H" (:use) (:import-from "CL" "CAR") (:intern "CAR"))"#,
            r#"(defpackage "NSS-H" (:use) (:import-from "CL" "CAR") (:shadowing-import-from "CL" "CAR"))"#,
        ]
        .map(|form| format!("(handler-case (progn (eval '{form}) nil) (program-error () t))")),
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
