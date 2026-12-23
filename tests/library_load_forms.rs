//! Forms that ASDF libraries evaluate while loading.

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
fn define_modify_macro_evaluates_the_place_once() {
    assert_prints(
        "(define-modify-macro appendf (&rest lists) append \"Append to a place.\") \
         (define-modify-macro addf (n &optional (m 10)) +) \
         (let ((tail (list 1)) (numbers (vector 1 2)) (index 0) (n 1)) \
           (appendf tail '(2) '(3)) \
           (addf (aref numbers (progn (incf index) 0)) 5) \
           (addf n 2 3) \
           (list tail numbers index n))",
        "((1 2 3) #(16 2) 1 6)",
    );
}

#[test]
fn define_modify_macro_rejects_other_lambda_list_keywords() {
    assert_prints(
        "(handler-case (macroexpand-1 '(define-modify-macro bad (&key k) +)) \
           (error () :rejected))",
        ":REJECTED",
    );
}

#[test]
fn method_body_keeps_declarations_and_names_a_block() {
    assert_prints(
        r#"(progn
             (defgeneric pick (x y))
             (defmethod pick ((x integer) y)
               "Return X early, ignoring Y."
               (declare (ignore y))
               (return-from pick (* x 2))
               0)
             (pick 21 nil))"#,
        "42",
    );
}

#[test]
fn setf_names_define_generic_functions() {
    assert_prints(
        r#"(progn
             (defclass cell () ((value :initform 0)))
             (defvar *returned* (defgeneric (setf slot-of) (new object)))
             (defmethod (setf slot-of) (new (object cell))
               (setf (slot-value object 'value) new)
               (return-from slot-of new))
             (defmethod (setf implicit) (new (object cell))
               (setf (slot-value object 'value) (+ new 1)))
             (let ((cell (make-instance 'cell)))
               (list (equal *returned* '(setf slot-of))
                     (setf (slot-of cell) 5)
                     (slot-value cell 'value)
                     (progn (setf (implicit cell) 8) (slot-value cell 'value)))))"#,
        "(T 5 5 9)",
    );
}

#[test]
fn nested_backquote_splices_into_unquote() {
    assert_prints(
        r#"(progn
             (defmacro once-only (specs &body forms)
               (let ((gensyms (mapcar (lambda (s) (declare (ignore s)) (gensym)) specs))
                     (names specs))
                 `(let ,(mapcar (lambda (g) `(,g (gensym))) gensyms)
                    `(let (,,@(mapcar (lambda (g n) ``(,,g ,,n)) gensyms names))
                       ,(let ,(mapcar (lambda (n g) `(,n ,g)) names gensyms)
                          ,@forms)))))
             (defmacro square (x) (once-only (x) `(* ,x ,x)))
             (list (square 3)
                   (let ((forms '(:x :y))) (eval ``(:b ,,@forms :c)))
                   (let ((none nil)) (eval ``(:b ,,@none :c)))))"#,
        "(9 (:B :X :Y :C) (:B :C))",
    );
}

#[test]
fn print_unreadable_object_writes_the_type_and_identity() {
    assert_prints(
        r##"(progn
             (defclass widget () ())
             (let* ((widget (make-instance 'widget))
                    (stream (make-string-output-stream))
                    (result (print-unreadable-object (widget stream :type t)
                              (write-string "body" stream)))
                    (typed (get-output-stream-string stream))
                    (identified (with-output-to-string (s)
                                  (print-unreadable-object (widget s :identity t)))))
               (list result
                     typed
                     (subseq identified 0 5)
                     (subseq identified (- (length identified) 1)))))"##,
        r##"(NIL "#<WIDGET body>" "#< 0x" ">")"##,
    );
}

#[test]
fn string_stream_macros_accept_declarations() {
    assert_prints(
        r#"(progn
             (list (with-input-from-string (s "a") (declare (ignore s)) 1)
                   (with-output-to-string (s) (declare (ignorable s)) (write-string "b" s))))"#,
        r#"(1 "b")"#,
    );
}

#[test]
fn declarations_accept_function_references() {
    assert_prints(
        r#"(progn
             (defun call-local ()
               (flet ((g () 1) (h () 2))
                 (declare (dynamic-extent #'g) (ignore #'h))
                 (g)))
             (call-local))"#,
        "1",
    );
}

#[test]
fn make_sequence_builds_each_sequence_type() {
    assert_prints(
        r#"(progn
             (list (make-sequence 'list 2 :initial-element 1)
                   (make-sequence 'simple-string 0)
                   (make-sequence '(string 2) 2 :initial-element #\a)
                   (make-sequence '(vector character) 1 :initial-element #\z)
                   (make-sequence 'simple-vector 2 :initial-element 7)
                   (make-sequence 'bit-vector 3)
                   (make-sequence '(array t 1) 1 :initial-element 4)
                   (make-sequence 'null 0)
                   (handler-case (make-sequence '(vector * 3) 2) (type-error () :size))
                   (handler-case (make-sequence 'cons 0) (type-error () :cons))
                   (handler-case (make-sequence 'null 1) (type-error () :null))
                   (handler-case (make-sequence '(array t 2) 2) (type-error () :rank))
                   (handler-case (make-sequence 'hash-table 0) (type-error () :unknown))))"#,
        r#"((1 1) "" "aa" "z" #(7 7) #(0 0 0) #(4) NIL :SIZE :CONS :NULL :RANK :UNKNOWN)"#,
    );
}

#[test]
fn setf_documentation_accepts_nil() {
    assert_prints(
        r#"(progn
             (list (setf (documentation 'copied 'function) (documentation 'car 'function))
                   (progn (setf (documentation 'copied 'function) "text")
                          (setf (documentation 'copied 'function) nil)
                          (documentation 'copied 'function))))"#,
        "(NIL NIL)",
    );
}
