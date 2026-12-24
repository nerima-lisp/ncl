//! Integration coverage for symbol cell predicates and the property list setter.

use ncl_runtime::Runtime;

fn check(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn fboundp_covers_special_operators_and_excludes_nil() {
    check(&[
        (
            "(list (fboundp 'let) (fboundp 'if) (fboundp 'car) (fboundp 'nosuch))",
            "(T T T NIL)",
        ),
        ("(fboundp nil)", "NIL"),
        (
            "(handler-case (progn (symbol-function nil) :defined) (undefined-function () :undefined))",
            ":UNDEFINED",
        ),
        ("(fboundp (copy-symbol nil t))", "NIL"),
    ]);
}

#[test]
fn keywords_are_external_constants_bound_to_themselves_however_interned() {
    check(&[
        ("(boundp :foo)", "T"),
        ("(let ((x :foo)) (symbol-value x))", ":FOO"),
        ("(progn (intern \"ZK5\" \"KEYWORD\") (boundp :zk5))", "T"),
        (
            "(list (boundp (intern \"ZK4\" \"KEYWORD\")) (multiple-value-list (find-symbol \"ZK4\" \"KEYWORD\")))",
            "(T (:ZK4 :EXTERNAL))",
        ),
        (
            "(progn ':zk6 (multiple-value-list (find-symbol \"ZK6\" \"KEYWORD\")))",
            "(:ZK6 :EXTERNAL)",
        ),
        (
            "(multiple-value-list (intern \"ZK7\" \"KEYWORD\"))",
            "(:ZK7 NIL)",
        ),
    ]);
}

#[test]
fn special_operator_p_is_true_exactly_for_special_operators() {
    check(&[
        (
            "(every #'special-operator-p '(block catch eval-when flet function go if labels let let* load-time-value locally macrolet multiple-value-call multiple-value-prog1 progn progv quote return-from setq symbol-macrolet tagbody the throw unwind-protect))",
            "T",
        ),
        (
            "(list (special-operator-p 'car) (special-operator-p 'when) (special-operator-p nil) (special-operator-p :if))",
            "(NIL NIL NIL NIL)",
        ),
        (
            "(handler-case (special-operator-p 1) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]);
}

#[test]
fn a_malformed_function_name_is_the_datum_of_its_type_error() {
    check(&[(
        "(let ((wrong nil)) \
           (dolist (reader (list #'fboundp #'fdefinition #'fmakunbound) wrong) \
             (dolist (name '(1 (x) (setf) (setf . foo) (setf foo . bar) (setf foo bar) (setf 1))) \
               (let ((datum (handler-case (list :value (funcall reader name)) \
                              (type-error (c) (type-error-datum c))))) \
                 (unless (equal datum name) (push (list reader name datum) wrong))))))",
        "NIL",
    )]);
}

#[test]
fn progv_leaves_variables_without_a_supplied_value_unbound() {
    check(&[
        (
            "(progn (defvar *progv-short* 0) (progv '(*progv-short*) '() (boundp '*progv-short*)))",
            "NIL",
        ),
        (
            "(progv '(*progv-first* *progv-second*) '(1) (list (symbol-value '*progv-first*) (boundp '*progv-second*)))",
            "(1 NIL)",
        ),
        (
            "(progv '(*progv-short*) '() (handler-case (symbol-value '*progv-short*) (unbound-variable (c) (cell-error-name c))))",
            "*PROGV-SHORT*",
        ),
        ("*progv-short*", "0"),
    ]);
}

#[test]
fn setf_symbol_plist_replaces_the_property_list() {
    check(&[
        ("(fboundp '(setf symbol-plist))", "T"),
        (
            "(list (setf (symbol-plist 'a) '(:b 1)) (get 'a :b) (symbol-plist 'a))",
            "((:B 1) 1 (:B 1))",
        ),
        ("(progn (setf (symbol-plist 'a) '(b 1)) (get 'a 'b))", "1"),
        (
            "(handler-case (setf (symbol-plist 1) nil) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]);
}
