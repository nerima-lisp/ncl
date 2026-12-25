//! `typep` answers the same for a class object as for the name of the class.

use ncl_runtime::Runtime;

#[test]
fn a_built_in_class_object_holds_what_its_name_holds() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(progn (defgeneric class-object-generic (x)) nil)", "NIL"),
        (
            "(let ((class (find-class 'compiled-function)))
               (mapcar (lambda (object) (typep object class))
                       (list (lambda () 1) #'car #'class-object-generic 'car)))",
            "(T T T NIL)",
        ),
        (
            "(let ((class (find-class 'compiled-function)))
               (list (typep (lambda () 1) (list 'and class 'function))
                     (typep (list #'car) (list 'cons class 'null))
                     (typep (list 'car) (list 'cons class 'null))))",
            "(T T NIL)",
        ),
        (
            "(let ((class (find-class 'integer)))
               (list (typep class (list 'eql class)) (typep class (list 'member class))
                     (typep 'integer (list 'eql class)) (typep 1 (list 'member class))))",
            "(T T NIL NIL)",
        ),
        (
            "(let ((mismatches nil))
               (dolist (name '(array base-string bignum bit-vector character compiled-function
                               complex cons double-float float function generic-function hash-table
                               integer list long-float null number package ratio rational readtable
                               real sequence short-float simple-array simple-base-string
                               simple-bit-vector simple-string simple-vector single-float
                               standard-generic-function stream string string-stream
                               structure-object symbol t vector)
                             mismatches)
                 (dolist (object (list 0 (expt 2 80) 1/2 1.5d0 #c(1 2) #\\a t nil :key 'symbol
                                       (list 1) \"ab\" #*01 #(1) (make-array '(2 2))
                                       (make-array 2 :element-type 'character :adjustable t)
                                       (make-array 2 :element-type 'bit :adjustable t)
                                       (make-array 2 :adjustable t)
                                       #'car (lambda () 1) #'class-object-generic
                                       (make-hash-table) *package* *readtable*
                                       (make-string-output-stream)))
                   (unless (eq (typep object name) (typep object (find-class name)))
                     (push (list name object) mismatches)))))",
            "NIL",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
