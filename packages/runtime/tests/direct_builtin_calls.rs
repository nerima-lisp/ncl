//! A call compiled to a direct native entry answers as `FUNCALL` of the same
//! function does, including the condition it signals.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_runtime::Runtime;

const BINARY: [&str; 16] = [
    "=", "/=", ">", ">=", "<=", "logand", "logior", "logxor", "rem", "mod", "eq", "eql", "<", "+",
    "-", "*",
];

const UNARY: [&str; 12] = [
    "zerop",
    "plusp",
    "minusp",
    "oddp",
    "evenp",
    "null",
    "not",
    "atom",
    "consp",
    "1+",
    "1-",
    "code-char",
];

/// Fixnums at both ends, every other numeric type, and non-numbers.
const VALUES: &str = "(list 0 1 -1 7 -2 most-positive-fixnum most-negative-fixnum
    (expt 2 80) (- (expt 2 80)) 1.5 -0.0 1/2 #c(1 2) 'a \"s\" #\\a nil t (cons 1 2))";

const OUTCOME: &str = "(defun direct-outcome (thunk)
    (handler-case (multiple-value-list (funcall thunk))
      (type-error (c)
        (list 'type-error (type-error-datum c) (type-error-expected-type c)))
      (serious-condition (c) (list (quote serious) (type-of c)))))";

fn runtime() -> Runtime {
    let mut runtime = Runtime::new().expect("runtime");
    runtime.eval(OUTCOME).expect("outcome helper");
    runtime
}

fn evaluate(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime.eval(source).expect(source);
    runtime.format_result(value)
}

#[test]
fn binary_calls_match_funcall() {
    let mut runtime = runtime();
    for name in BINARY {
        let source = format!(
            "(let ((bad '()))
               (dolist (a {VALUES} bad)
                 (dolist (b {VALUES})
                   (let ((x (direct-outcome (lambda () ({name} a b))))
                         (y (direct-outcome (lambda () (funcall #'{name} a b)))))
                     (unless (equal x y) (push (list a b x y) bad))))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn unary_calls_match_funcall() {
    let mut runtime = runtime();
    for name in UNARY {
        let source = format!(
            "(let ((bad '()))
               (dolist (a {VALUES} bad)
                 (let ((x (direct-outcome (lambda () ({name} a))))
                       (y (direct-outcome (lambda () (funcall #'{name} a)))))
                   (unless (equal x y) (push (list a x y) bad)))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn code_char_boundaries_match_funcall() {
    let mut runtime = runtime();
    let source = "(let ((bad '()))
      (dolist (a (list -1 0 127 #xD7FF #xD800 #xDFFF #xE000 #x10FFFF #x110000
                       (expt 2 80) 1.5 'a nil) bad)
        (let ((x (direct-outcome (lambda () (code-char a))))
              (y (direct-outcome (lambda () (funcall #'code-char a)))))
          (unless (equal x y) (push (list a x y) bad)))))";
    assert_eq!(evaluate(&mut runtime, source), "NIL");
    assert_eq!(
        evaluate(
            &mut runtime,
            "(length (multiple-value-list (code-char (floor 127 1))))"
        ),
        "1"
    );
    assert_eq!(
        evaluate(
            &mut runtime,
            "(flet ((code-char (x) (list x))) (code-char 65))"
        ),
        "(65)"
    );
}

#[test]
fn cons_stores_match_funcall() {
    let mut runtime = runtime();
    for name in ["rplaca", "rplacd"] {
        let source = format!(
            "(let ((bad '()))
               (dolist (target (list (cons 1 2) nil 3 \"s\") bad)
                 (let* ((a (if (consp target) (cons 1 2) target))
                        (b (if (consp target) (cons 1 2) target))
                        (x (direct-outcome (lambda () ({name} a (list 9)))))
                        (y (direct-outcome (lambda () (funcall #'{name} b (list 9))))))
                   (unless (equal x y) (push (list target x y) bad)))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn a_direct_call_returns_one_value_after_a_multiple_value_argument() {
    let mut runtime = runtime();
    for form in [
        "(= 3 (floor 7 2))",
        "(eq (floor 7 2) 3)",
        "(zerop (floor 7 2))",
        "(+ 1 (floor 7 2))",
        "(cons 1 (floor 7 2))",
        "(car (list (floor 7 2)))",
        "(null (values nil t))",
        "(not (values nil t))",
    ] {
        let source = format!("(length (multiple-value-list {form}))");
        assert_eq!(evaluate(&mut runtime, &source), "1", "eval {form}");
        let source = format!("(length (multiple-value-list (funcall (lambda () {form}))))");
        assert_eq!(evaluate(&mut runtime, &source), "1", "compiled {form}");
    }
}

#[test]
fn local_and_shadowing_functions_are_not_replaced() {
    let mut runtime = runtime();
    assert_eq!(
        evaluate(&mut runtime, "(flet ((null (x) (list 7 x))) (null 1))"),
        "(7 1)"
    );
    assert_eq!(
        evaluate(&mut runtime, "(flet ((+ (a b) (list a b))) (+ 1 2))"),
        "(1 2)"
    );
    for source in [
        "(defpackage :direct-shadow (:use :common-lisp) (:shadow \"EQ\"))",
        "(defun direct-shadow::eq (a b) (list a b))",
    ] {
        runtime.eval(source).expect(source);
    }
    assert_eq!(evaluate(&mut runtime, "(direct-shadow::eq 1 2)"), "(1 2)");
}

#[test]
fn a_store_through_a_direct_entry_survives_a_collection() {
    let mut runtime = runtime();
    runtime.set_strict_forwarding(true);
    runtime
        .eval("(defun direct-store (cell) (rplaca cell (list 1 2)) (rplacd cell (list 3)) cell)")
        .expect("define");
    runtime.set_gc_stress(true);
    assert_eq!(
        evaluate(&mut runtime, "(direct-store (cons nil nil))"),
        "((1 2) 3)"
    );
}

/// Every kind of array, and some non-arrays.
const ARRAYS: &str = "(defun direct-arrays ()
    (list (vector 10 20 30)
          (make-array 3 :initial-element 0)
          (make-array '(2 3) :initial-contents '((1 2 3) (4 5 6)))
          (make-array 4 :fill-pointer 2 :initial-element 7)
          (make-array 2 :displaced-to (vector 1 2 3) :displaced-index-offset 1)
          (make-array 3 :adjustable t :initial-element 1)
          (make-array 3 :element-type '(unsigned-byte 8) :initial-element 0)
          (make-array 3 :element-type 'bit :initial-element 0)
          (make-string 3 :initial-element #\\a)
          5 nil (list 1 2)))";

const CONTENTS: &str = "(defun direct-contents (a)
    (if (arrayp a)
        (let ((all '()))
          (dotimes (i (array-total-size a) all)
            (push (row-major-aref a i) all)))
        a))";

const SUBSCRIPTS: &str = "(list -1 0 1 2 3 1.5 'a (expt 2 80))";

fn array_runtime() -> Runtime {
    let mut runtime = runtime();
    for source in [ARRAYS, CONTENTS] {
        runtime.eval(source).expect(source);
    }
    runtime
}

/// Compare a direct call with `FUNCALL` for every array, subscript and, for a
/// store, value. A store compares the whole array afterwards.
fn array_call_matches(runtime: &mut Runtime, name: &str, rank: usize, store: bool) {
    let subscripts = ["i", "j"][..rank].join(" ");
    let value = if store { "v" } else { "" };
    let values = if store {
        "(list 1 #\\b 'x 300)"
    } else {
        "(list 0)"
    };
    let columns = if rank == 2 { SUBSCRIPTS } else { "(list 0)" };
    let source = format!(
        "(let ((bad '()))
           (dotimes (k (length (direct-arrays)) bad)
             (dolist (i {SUBSCRIPTS})
               (dolist (j {columns})
                 (dolist (v {values})
                   (let* ((a (nth k (direct-arrays)))
                          (b (nth k (direct-arrays)))
                          (x (direct-outcome (lambda () ({name} a {subscripts} {value}))))
                          (y (direct-outcome (lambda () (funcall #'{name} b {subscripts} {value})))))
                     (unless (and (equal (subst :array a x) (subst :array b y))
                                  (equal (direct-contents a) (direct-contents b)))
                       (push (list k i j v x y) bad))))))))"
    );
    assert_eq!(evaluate(runtime, &source), "NIL", "{name} rank {rank}");
}

#[test]
fn array_reads_match_funcall() {
    let mut runtime = array_runtime();
    for (name, rank) in [("aref", 1), ("aref", 2), ("svref", 1)] {
        array_call_matches(&mut runtime, name, rank, false);
    }
}

#[test]
fn array_stores_match_funcall() {
    let mut runtime = array_runtime();
    for (name, rank) in [
        ("ncl-ext::aref-set", 1),
        ("ncl-ext::aref-set", 2),
        ("ncl-ext::svref-set", 1),
    ] {
        array_call_matches(&mut runtime, name, rank, true);
    }
}

#[test]
fn structure_calls_match_funcall() {
    let mut runtime = runtime();
    for source in [
        "(defstruct direct-point x y)",
        "(defstruct (direct-point3 (:include direct-point)) z)",
        "(defun direct-objects ()
           (list (make-direct-point :x 1 :y 2) (make-direct-point3 :x 3 :z 4)
                 5 nil (vector 1 2)))",
        "(defun direct-layout (o)
           (dotimes (i 200)
             (if (common-lisp::%structure-p o i) (return i))))",
        // Every layout of the fixtures, and two words that name none.
        "(defun direct-layouts ()
           (let ((all (list -1 'a)))
             (dotimes (i 200 all)
               (dolist (o (direct-objects))
                 (if (and (common-lisp::%structure-p o i) (not (member i all)))
                     (push i all))))))",
        // `EQUALP` compares structures by identity, so read the slots.
        "(defun direct-slots (o)
           (flet ((slot (i) (funcall #'common-lisp::%structure-ref o i (direct-layout o))))
             (cond ((direct-point3-p o) (list (slot 0) (slot 1) (slot 2)))
                   ((direct-point-p o) (list (slot 0) (slot 1)))
                   ((vectorp o) (list (svref o 0) (svref o 1)))
                   (t o))))",
    ] {
        runtime.eval(source).expect(source);
    }
    let reads = "(let ((bad '()))
        (dotimes (k (length (direct-objects)) bad)
          (dolist (i (list -1 0 1 2 3 9 'a))
            (dolist (l (direct-layouts))
              (let* ((o (nth k (direct-objects)))
                     (x (direct-outcome (lambda () (common-lisp::%structure-ref o i l))))
                     (y (direct-outcome
                          (lambda () (funcall #'common-lisp::%structure-ref o i l)))))
                (unless (equal x y) (push (list :ref k i l x y) bad))))))
        (dotimes (k (length (direct-objects)) bad)
          (dotimes (i 200)
            (let* ((o (nth k (direct-objects)))
                   (x (direct-outcome (lambda () (common-lisp::%structure-p o i))))
                   (y (direct-outcome (lambda () (funcall #'common-lisp::%structure-p o i)))))
              (unless (equal x y) (push (list :p k i x y) bad)))))
        (dotimes (k (length (direct-objects)) bad)
          (dolist (i (list -1 'a (expt 2 40)))
            (let* ((o (nth k (direct-objects)))
                   (x (direct-outcome (lambda () (common-lisp::%structure-p o i))))
                   (y (direct-outcome (lambda () (funcall #'common-lisp::%structure-p o i)))))
              (unless (equal x y) (push (list :p k i x y) bad))))))";
    assert_eq!(evaluate(&mut runtime, reads), "NIL");
    let stores = "(let ((bad '()))
        (dotimes (k (length (direct-objects)) bad)
          (dolist (i (list -1 0 1 2 3 9 'a))
            (dolist (l (direct-layouts))
              (let* ((a (nth k (direct-objects)))
                     (b (nth k (direct-objects)))
                     (x (direct-outcome (lambda () (common-lisp::%structure-set a i :new l))))
                     (y (direct-outcome
                          (lambda () (funcall #'common-lisp::%structure-set b i :new l)))))
                (unless (and (equal (subst :object a x) (subst :object b y))
                             (equal (direct-slots a) (direct-slots b)))
                  (push (list k i l x y) bad)))))))";
    assert_eq!(evaluate(&mut runtime, stores), "NIL");
    assert_eq!(
        evaluate(
            &mut runtime,
            "(mapcar (lambda (o) (list (direct-point-p o) (direct-point3-p o))) (direct-objects))"
        ),
        "((T NIL) (T T) (NIL NIL) (NIL NIL) (NIL NIL))"
    );
}

#[test]
fn array_and_structure_entries_survive_a_collection() {
    let mut runtime = runtime();
    runtime.set_strict_forwarding(true);
    for source in [
        "(defstruct direct-cell value)",
        "(defun direct-fill ()
           (let ((v (make-array 2))
                 (m (make-array '(2 2)))
                 (s (make-direct-cell)))
             (setf (svref v 0) (list 1) (aref v 1) (list 2)
                   (aref m 1 1) (list 3) (direct-cell-value s) (list 4))
             (list (svref v 0) (aref v 1) (aref m 1 1) (direct-cell-value s))))",
    ] {
        runtime.eval(source).expect(source);
    }
    runtime.set_gc_stress(true);
    assert_eq!(evaluate(&mut runtime, "(direct-fill)"), "((1) (2) (3) (4))");
}

/// The text `render` gives for each number from 1 to `count`.
fn repeated(count: usize, render: impl Fn(usize) -> String) -> String {
    (1..=count).map(render).collect()
}

/// A runtime that knows structures of each of `sizes` slots, with the layout of
/// the one of N slots in `*direct-layout-N*`.
fn constructor_runtime(sizes: &[usize]) -> Runtime {
    let mut runtime = runtime();
    runtime
        .eval(
            // The layout of an object comes after those it includes.
            "(defun direct-own-layout (o)
               (let ((own nil))
                 (dotimes (i 200 own)
                   (if (common-lisp::%structure-p o i) (setq own i)))))",
        )
        .expect("layout helper");
    for size in sizes {
        let slots = repeated(*size, |slot| format!(" s{slot}"));
        for source in [
            format!("(defstruct direct-sized-{size}{slots})"),
            format!(
                "(defvar *direct-layout-{size}* (direct-own-layout (make-direct-sized-{size})))"
            ),
        ] {
            runtime.eval(&source).expect(&source);
        }
    }
    runtime
}

#[test]
fn a_constructor_keeps_its_arguments_through_a_collection() {
    let sizes = [0, 1, 3, 4, 6, 7, 8, 9];
    let mut runtime = constructor_runtime(&sizes);
    runtime.set_strict_forwarding(true);
    runtime.set_gc_stress(true);
    for size in sizes {
        let slots = repeated(size, |slot| format!(" (list {slot})"));
        let lists = repeated(size, |slot| format!(" (list (list {slot}))"));
        let layout = format!("*direct-layout-{size}*");
        let reads = repeated(size, |slot| {
            format!(" (common-lisp::%structure-ref o (1- {slot}) {layout})")
        });
        let expected = repeated(size, |slot| format!(" ({slot})"));
        for made in [
            format!("(common-lisp::%structure-make {layout}{slots})"),
            format!("(car (mapcar #'common-lisp::%structure-make (list {layout}){lists}))"),
        ] {
            let source = format!("(let ((o {made})) (list (direct-sized-{size}-p o){reads}))");
            assert_eq!(
                evaluate(&mut runtime, &source),
                format!("(T{expected})"),
                "{source}"
            );
        }
    }
}

#[test]
fn a_constructor_returns_one_value() {
    let mut runtime = constructor_runtime(&[1]);
    let source = "(length (multiple-value-list
        (common-lisp::%structure-make *direct-layout-1* (floor 7 2))))";
    assert_eq!(evaluate(&mut runtime, source), "1");
}

#[test]
fn a_rejected_constructor_call_matches_a_call_from_rust() {
    let mut runtime = constructor_runtime(&[1, 8]);
    for arguments in [
        &["'a", "1"][..],
        &["-1", "1"],
        &["(expt 2 40)", "1"],
        &["(expt 2 80)", "1"],
        &["100000", "1"],
        &["*direct-layout-1*"],
        &["*direct-layout-1*", "1", "2"],
        &["*direct-layout-8*", "1", "2", "3", "4", "5", "6", "7"],
    ] {
        let direct = arguments.join(" ");
        let lists = format!("(list {})", arguments.join(") (list "));
        let source = format!(
            "(let ((x (direct-outcome (lambda () (common-lisp::%structure-make {direct}))))
                   (y (direct-outcome
                        (lambda () (mapcar #'common-lisp::%structure-make {lists})))))
               (list (equal x y) (not (member (car x) '(type-error serious)))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "(T NIL)", "{direct}");
    }
    let source = "(car (direct-outcome (lambda () (apply #'common-lisp::%structure-make nil))))";
    assert_eq!(evaluate(&mut runtime, source), "SERIOUS");
}
