//! CLHS TYPE-OF 1.a: the answer is a subtype of every standard type that holds
//! the object.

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
fn numbers_characters_and_symbols_name_their_narrowest_type() {
    check(&[
        ("(list (type-of 0) (type-of 1))", "(BIT BIT)"),
        (
            "(list (type-of 2) (type-of most-positive-fixnum) (type-of -1))",
            "((INTEGER 0 4611686018427387903) (INTEGER 0 4611686018427387903) FIXNUM)",
        ),
        (
            "(list (type-of (1+ most-positive-fixnum)) (type-of (1- most-negative-fixnum)))",
            "((INTEGER (4611686018427387903)) BIGNUM)",
        ),
        (
            "(list (type-of #\\a) (type-of #\\Newline) (type-of (code-char 955)))",
            "(STANDARD-CHAR STANDARD-CHAR CHARACTER)",
        ),
        (
            "(list (type-of t) (type-of nil) (type-of :a) (type-of 'a))",
            "(BOOLEAN NULL KEYWORD SYMBOL)",
        ),
    ]);
}

#[test]
fn arrays_name_their_element_type_rank_and_simplicity() {
    check(&[
        (
            "(mapcar #'type-of (list \"ab\" #*01 #(1)))",
            "(SIMPLE-BASE-STRING SIMPLE-BIT-VECTOR SIMPLE-VECTOR)",
        ),
        (
            "(mapcar (lambda (element) (type-of (make-array 2 :element-type element :adjustable t)))
                     '(character bit t double-float))",
            "(BASE-STRING BIT-VECTOR VECTOR VECTOR)",
        ),
        ("(type-of (make-array '(2 2) :adjustable t))", "ARRAY"),
        (
            "(let* ((floats (make-array 2 :element-type 'double-float)) (type (type-of floats)))
               (list (typep floats type) (subtypep type 'vector) (subtypep type 'simple-vector)))",
            "(T T NIL)",
        ),
    ]);
}

#[test]
fn functions_and_streams_name_their_class() {
    check(&[
        (
            "(progn (defgeneric narrowing-generic (x))
                    (mapcar #'type-of (list #'car (lambda () 1) #'narrowing-generic)))",
            "(COMPILED-FUNCTION FUNCTION STANDARD-GENERIC-FUNCTION)",
        ),
        (
            "(multiple-value-list (subtypep 'standard-generic-function 'compiled-function))",
            "(T T)",
        ),
        ("(type-of (make-string-output-stream))", "STRING-STREAM"),
        (
            "(let ((class (find-class 'string-stream)))
               (setf (class-name class) 'renamed-stream)
               (eq (type-of (make-string-output-stream)) class))",
            "T",
        ),
    ]);
}

#[test]
fn a_structure_names_its_class_while_the_name_denotes_it() {
    check(&[
        (
            "(progn (defstruct narrowing-point x) (type-of (make-narrowing-point)))",
            "NARROWING-POINT",
        ),
        (
            "(let ((point (make-narrowing-point)) (class (find-class 'narrowing-point)))
               (setf (find-class 'narrowing-point) nil)
               (list (eq (type-of point) class) (typep point (type-of point))))",
            "(T T)",
        ),
        (
            "(progn (defstruct narrowing-renamed x)
                    (let ((object (make-narrowing-renamed)) (class (find-class 'narrowing-renamed)))
                      (mapcar (lambda (name)
                                (setf (class-name class) name)
                                (let ((type (type-of object)))
                                  (if (eq type class) (typep object type) type)))
                              '(nil narrowing-point narrowing-renamed))))",
            "(T T NARROWING-RENAMED)",
        ),
    ]);
}

#[test]
fn the_answer_is_a_subtype_of_each_standard_type_holding_the_object() {
    check(&[
        ("(defstruct narrowing-pair a b)", "NARROWING-PAIR"),
        ("(progn (defgeneric narrowing-generic-pair (x)) nil)", "NIL"),
        (
            "(let ((failures nil))
               (dolist (object (list 0 1 2 -1 most-positive-fixnum (expt 2 80) (- (expt 2 80))
                                     1/2 1.5d0 #c(1 2) #c(1.0 2.0) #\\a (code-char 955)
                                     t nil :key 'symbol (list 1) \"ab\" #*01 #(1)
                                     (make-array 2 :element-type 'double-float)
                                     (make-array 2 :element-type 'character :adjustable t)
                                     (make-array 2 :element-type 'bit :adjustable t)
                                     (make-array 2 :adjustable t) (make-array '(2 2))
                                     #'car (lambda () 1) #'narrowing-generic-pair
                                     (make-hash-table) *package* *readtable*
                                     (make-string-output-stream) (make-narrowing-pair)
                                     (find-class 'integer))
                               failures)
                 (dolist (type '(array base-char base-string bignum bit bit-vector boolean
                                 character compiled-function complex condition cons double-float
                                 fixnum float function generic-function hash-table integer keyword
                                 list null number package random-state ratio rational readtable
                                 real sequence signed-byte simple-array simple-base-string
                                 simple-bit-vector simple-string simple-vector standard-char
                                 standard-generic-function stream string structure-object symbol
                                 t unsigned-byte vector))
                   (when (typep object type)
                     (unless (equal (multiple-value-list (subtypep (type-of object) type)) '(t t))
                       (push (list (type-of object) type) failures))))))",
            "NIL",
        ),
    ]);
}
