//! Keyword arguments of compiled functions (CLHS 3.4.1.4 and 3.5.1).

use ncl_runtime::Runtime;

const KEYED: &str = "(progn
  (defun keyed (&key (a :no-a a-p) (b (list a) b-p)) (list a a-p b b-p))
  (defun keyed-list (&rest all &key (a :no-a a-p) (b (list a) b-p))
    (declare (ignore all))
    (list a a-p b b-p))
  (defun open-keyed (&key (a :no-a a-p) (b (list a) b-p) &allow-other-keys)
    (list a a-p b b-p))
  (defun open-keyed-list (&rest all &key (a :no-a a-p) (b (list a) b-p) &allow-other-keys)
    (declare (ignore all))
    (list a a-p b b-p))
  (defun mixed (x &optional (y :no-y y-p) &key (a :no-a a-p) (b (list a) b-p))
    (list x y y-p a a-p b b-p))
  (defun mixed-list (x &optional (y :no-y y-p) &rest all &key (a :no-a a-p) (b (list a) b-p))
    (declare (ignore all))
    (list x y y-p a a-p b b-p))
  (defun outcome (function arguments)
    (handler-case (apply function arguments)
      (program-error () :program-error)))
  (defun differences (function listed arguments depth)
    (let ((found (if (equal (outcome function arguments) (outcome listed arguments))
                     nil
                     (list arguments))))
      (if (= depth 0)
          found
          (dolist (word '(:a :b :c :allow-other-keys nil 1) found)
            (setq found
                  (append (differences function listed (cons word arguments) (- depth 1))
                          found))))))
  :defined)";

fn check(runtime: &mut Runtime, forms: &[(&str, &str)]) {
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

fn keyed_runtime() -> Runtime {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    check(&mut runtime, &[(KEYED, ":DEFINED")]);
    runtime
}

#[test]
fn each_keyword_gets_its_leftmost_argument_or_its_default() {
    check(
        &mut keyed_runtime(),
        &[
            ("(keyed)", "(:NO-A NIL (:NO-A) NIL)"),
            ("(keyed :a 1)", "(1 T (1) NIL)"),
            ("(keyed :b 2)", "(:NO-A NIL 2 T)"),
            ("(keyed :a 1 :b 2)", "(1 T 2 T)"),
            ("(keyed :b 2 :a 1)", "(1 T 2 T)"),
            ("(keyed :a nil :b nil)", "(NIL T NIL T)"),
            ("(keyed :a 1 :a 2)", "(1 T (1) NIL)"),
            ("(keyed :b 1 :b 2)", "(:NO-A NIL 1 T)"),
            ("(keyed :a 1 :b 2 :a 3)", "(1 T 2 T)"),
            ("(keyed :a 1 :b 2 :a 3 :b 4 :a 5)", "(1 T 2 T)"),
            ("(keyed :a :b :b :a)", "(:B T :A T)"),
            ("(mixed 0)", "(0 :NO-Y NIL :NO-A NIL (:NO-A) NIL)"),
            ("(mixed 0 1)", "(0 1 T :NO-A NIL (:NO-A) NIL)"),
            ("(mixed 0 1 :b 2)", "(0 1 T :NO-A NIL 2 T)"),
            ("(mixed 0 1 :b 2 :a 3)", "(0 1 T 3 T 2 T)"),
        ],
    );
}

#[test]
fn unknown_and_odd_arguments_are_program_errors_unless_allowed() {
    let mut runtime = keyed_runtime();
    for call in [
        "(keyed :a)",
        "(keyed :a 1 :b)",
        "(keyed :c 1)",
        "(keyed :a 1 :c 2)",
        "(keyed 1 2)",
        "(keyed :c 1 :allow-other-keys nil)",
        "(keyed :c 1 :allow-other-keys nil :allow-other-keys t)",
        "(open-keyed :a)",
        "(mixed 0 1 :a)",
        "(mixed)",
    ] {
        let form = format!("(handler-case {call} (program-error () :program-error))");
        check(&mut runtime, &[(form.as_str(), ":PROGRAM-ERROR")]);
    }
    check(
        &mut runtime,
        &[
            ("(keyed :a 1 :allow-other-keys nil)", "(1 T (1) NIL)"),
            ("(keyed :c 1 :allow-other-keys t :a 2)", "(2 T (2) NIL)"),
            (
                "(keyed :allow-other-keys t :allow-other-keys nil :c 1)",
                "(:NO-A NIL (:NO-A) NIL)",
            ),
            ("(open-keyed :c 1 :b 2)", "(:NO-A NIL 2 T)"),
        ],
    );
}

#[test]
fn calls_agree_with_functions_that_search_the_argument_list() {
    check(
        &mut keyed_runtime(),
        &[
            ("(differences #'keyed #'keyed-list nil 4)", "NIL"),
            ("(differences #'open-keyed #'open-keyed-list nil 3)", "NIL"),
            ("(differences #'mixed #'mixed-list nil 4)", "NIL"),
            ("(differences #'mixed #'mixed-list '(:b 1) 2)", "NIL"),
            (
                "(differences #'keyed #'keyed-list '(:a 1 :b 2 :a 3) 2)",
                "NIL",
            ),
            (
                "(differences #'keyed #'keyed-list '(:a 1 :b 2 :a 3 :b 4) 2)",
                "NIL",
            ),
        ],
    );
}

#[test]
fn defaults_run_in_order_and_only_for_absent_keywords() {
    check(
        &mut keyed_runtime(),
        &[
            (
                "(progn
                   (defvar *log* nil)
                   (defun note (name value) (push name *log*) value)
                   (defun noted (&key (a (note :a 1)) (b (note :b (+ a 1))) (c (note :c (+ a b))))
                     (list a b c (reverse *log*)))
                   :defined)",
                ":DEFINED",
            ),
            ("(let ((*log* nil)) (noted))", "(1 2 3 (:A :B :C))"),
            ("(let ((*log* nil)) (noted :b 5))", "(1 5 6 (:A :C))"),
            ("(let ((*log* nil)) (noted :c 0 :a 3))", "(3 4 0 (:B))"),
            (
                "(progn
                   (defvar *depth* 0)
                   (defun depth () *depth*)
                   (defun deep (&key ((:depth *depth*) 7) (seen (depth))) (list seen (depth)))
                   (list (deep) (deep :depth 2) (deep :seen 1 :depth 3) *depth*))",
                "((7 7) (2 2) (1 3) 0)",
            ),
        ],
    );
}

#[test]
fn keywords_need_not_be_in_the_keyword_package() {
    check(
        &mut keyed_runtime(),
        &[
            ("(funcall (lambda (&key ((w x) 1)) x) 'w 2)", "2"),
            ("(funcall (lambda (&key ((w x) 1)) x))", "1"),
            ("(funcall (lambda (&key ((nil x) 1)) x) nil 2)", "2"),
            ("(funcall (lambda (&key ((nil x) 1)) x))", "1"),
            ("(funcall (lambda (&key ((t x) 1)) x) t 2)", "2"),
            ("(funcall (lambda (&key ((t x) 1)) x))", "1"),
        ],
    );
}

#[test]
fn lists_with_many_keywords_or_arguments_bind_every_parameter() {
    check(
        &mut keyed_runtime(),
        &[
            (
                "(progn
                   (defun eight (&key a b c d e f g h) (list a b c d e f g h))
                   (defun nine (&key a b c d e f g h i) (list a b c d e f g h i))
                   (defun wide (p q r s u &key a b) (list p q r s u a b))
                   :defined)",
                ":DEFINED",
            ),
            ("(eight :h 1 :a 2 :d 3 :e 4)", "(2 NIL NIL 3 4 NIL NIL 1)"),
            (
                "(eight :h 1 :a 2 :d 3 :e 4 :g 5)",
                "(2 NIL NIL 3 4 NIL 5 1)",
            ),
            ("(nine :i 1 :a 2)", "(2 NIL NIL NIL NIL NIL NIL NIL 1)"),
            ("(wide 1 2 3 4 5)", "(1 2 3 4 5 NIL NIL)"),
            ("(wide 1 2 3 4 5 :b 6 :a 7)", "(1 2 3 4 5 7 6)"),
        ],
    );
}

#[test]
fn arguments_survive_a_collection_at_every_allocation() {
    let mut runtime = keyed_runtime();
    check(
        &mut runtime,
        &[(
            "(progn
               (defun gather (&key (a (list :no-a)) (b (list a :no-b)) c)
                 (list (list :fresh) a b c))
               (defun capture (&key (a (list :no-a)) (b (list a)))
                 (let ((c (list a b)))
                   (labels ((read-a () a)
                            (read-all () (list (read-a) b c)))
                     (funcall #'read-all))))
               :defined)",
            ":DEFINED",
        )],
    );
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    check(
        &mut runtime,
        &[
            ("(gather)", "((:FRESH) (:NO-A) ((:NO-A) :NO-B) NIL)"),
            (
                "(gather :c (list 1 2) :b (list 3) :a (list 4))",
                "((:FRESH) (4) (3) (1 2))",
            ),
            (
                "(gather :c (list 1) :b (list 2) :a (list 3) :a (list 4) :b (list 5))",
                "((:FRESH) (3) (2) (1))",
            ),
            ("(capture :b (list 1))", "((:NO-A) (1) ((:NO-A) (1)))"),
        ],
    );
}

#[test]
fn a_call_with_declared_keywords_does_not_need_the_runtime_helpers() {
    let mut runtime = keyed_runtime();
    check(
        &mut runtime,
        &[(
            "(dolist (name '(ncl-ext::make-rest-list ncl-ext::check-keywords
                             ncl-ext::keyword-value ncl-ext::keyword-supplied-p)
                      :unbound)
               (fmakunbound name))",
            ":UNBOUND",
        )],
    );
    check(
        &mut runtime,
        &[
            ("(keyed)", "(:NO-A NIL (:NO-A) NIL)"),
            ("(keyed :b 2 :a 1)", "(1 T 2 T)"),
            ("(mixed 0 1 :b 2)", "(0 1 T :NO-A NIL 2 T)"),
        ],
    );
    assert!(runtime.eval("(keyed :c 1 :allow-other-keys t)").is_err());
}
