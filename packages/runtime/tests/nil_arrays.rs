//! Arrays whose element type is the empty type, and element type upgrading.

use ncl_runtime::Runtime;

fn check(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let mut mismatches = Vec::new();
    for (source, expected) in cases {
        let printed = match runtime.eval(source) {
            Ok(value) => runtime.format_result(value),
            Err(error) => format!("error: {error}"),
        };
        if printed != *expected {
            mismatches.push(format!("{source}\n  expected {expected}\n  got {printed}"));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn nil_element_vector_length_does_not_reject_its_placeholders() {
    check(&[("(length (make-array 3 :element-type nil))", "3")]);
}

#[test]
fn vectors_of_nil_are_strings_but_not_base_strings() {
    check(&[
        (
            "(let ((v (make-array 3 :element-type nil)))
               (mapcar (lambda (type) (if (typep v type) 1 0))
                       '(string simple-string (vector nil) (simple-array nil (3))
                         base-string simple-base-string (vector character) (vector t)
                         simple-vector bit-vector)))",
            "(1 1 1 1 0 0 0 0 0 0)",
        ),
        (
            "(let ((v (make-array 3 :element-type nil :adjustable t)))
               (list (typep v 'string) (typep v 'simple-string) (type-of v)))",
            "(T NIL STRING)",
        ),
        (
            "(type-of (make-array 0 :element-type nil))",
            "SIMPLE-STRING",
        ),
        (
            "(array-element-type (make-array 0 :element-type nil))",
            "NIL",
        ),
        (
            "(mapcar (lambda (v) (list (stringp v) (simple-string-p v)))
                     (list (make-array 0 :element-type nil) (make-array 3 :element-type nil)
                           (adjust-array (make-array 1 :element-type nil) 2)
                           (make-array 3 :element-type nil :fill-pointer 0)
                           (make-array 3 :element-type nil :adjustable t)
                           (make-array '(1 1) :element-type nil)))",
            "((T T) (T T) (T T) (T NIL) (T NIL) (NIL NIL))",
        ),
        (
            "(mapcar (lambda (pair) (multiple-value-list (subtypep (car pair) (cadr pair))))
                     '((string (vector character)) (string base-string)
                       ((vector nil) string) ((vector nil) base-string)
                       (base-string string) ((vector character) string)
                       (simple-string (simple-array character (*)))))",
            "((NIL T) (NIL T) (T T) (NIL T) (T T) (T T) (NIL T))",
        ),
    ]);
}

/// CLHS STRING: `(string size)` is the union of `(array c (size))` for every
/// subtype `c` of `character`.
#[test]
fn a_sized_string_type_includes_the_vectors_of_nil() {
    check(&[
        (
            "(let ((v (make-array 3 :element-type nil)))
               (mapcar (lambda (type) (if (typep v type) 1 0))
                       '((string 3) (string *) (simple-string 3) (simple-string *)
                         (string 2) (simple-string 2) (base-string 3) (base-string *)
                         (simple-base-string 3))))",
            "(1 1 1 1 0 0 0 0 0)",
        ),
        (
            "(let ((v (make-array 3 :element-type nil :adjustable t)))
               (list (typep v '(string 3)) (typep v '(simple-string 3))))",
            "(T NIL)",
        ),
        (
            "(mapcar (lambda (type) (if (typep \"abc\" type) 1 0))
                     '((string 3) (string *) (simple-string 3) (string 2) (base-string 3)))",
            "(1 1 1 0 1)",
        ),
        (
            "(mapcar (lambda (pair) (multiple-value-list (subtypep (car pair) (cadr pair))))
                     '(((string *) (vector character)) ((string 17) (vector character 17))
                       ((simple-string *) (simple-array character (*)))
                       ((simple-string 17) (simple-array character (17)))
                       ((vector character 17) (string 17)) ((vector nil 17) (string 17))
                       ((string 17) string) (string (string *)) ((string 17) (string 16))
                       ((base-string 17) (string 17)) ((string 17) (base-string 17))))",
            "((NIL T) (NIL T) (NIL T) (NIL T) (T T) (T T) (T T) (T T) (NIL T) (T T) (NIL T))",
        ),
    ]);
}

#[test]
fn coercing_to_a_sized_string_type_makes_a_vector_of_characters() {
    check(&[
        (
            "(mapcar (lambda (type)
                       (let ((made (coerce '(#\\a #\\b) type)))
                         (list made (array-element-type made))))
                     '((string 2) (string *) (simple-string 2) (simple-string *)))",
            "((\"ab\" CHARACTER) (\"ab\" CHARACTER) (\"ab\" CHARACTER) (\"ab\" CHARACTER))",
        ),
        ("(array-element-type (coerce '() '(string 0)))", "CHARACTER"),
        (
            "(let ((v (make-array 2 :element-type nil))) (eq v (coerce v '(string 2))))",
            "T",
        ),
        (
            "(handler-case (coerce '(#\\a) '(or (string 1) (vector t))) (type-error () :error))",
            ":ERROR",
        ),
    ]);
}

#[test]
fn an_empty_vector_of_nil_equals_the_empty_string() {
    check(&[
        ("(equal (make-array 0 :element-type nil) \"\")", "T"),
        ("(equal \"\" (make-array 0 :element-type nil))", "T"),
        ("(equalp (make-array 0 :element-type nil) #())", "T"),
        (
            "(= (sxhash \"\") (sxhash (make-array 0 :element-type nil)))",
            "T",
        ),
        ("(array-element-type (coerce nil '(vector nil)))", "NIL"),
        ("(array-element-type (concatenate '(array nil (*))))", "NIL"),
        (
            "(concatenate 'string \"a\" (make-array 0 :element-type nil) \"b\")",
            "\"ab\"",
        ),
        (
            "(parse-integer (make-array 0 :element-type nil) :junk-allowed t)",
            "NIL",
        ),
        (
            "(write-to-string (make-array 0 :element-type nil) :escape t :readably nil)",
            "\"\\\"\\\"\"",
        ),
    ]);
}

#[test]
fn vectors_of_nil_with_a_length_can_be_hashed_and_printed() {
    check(&[(
        "(let ((v (make-array 3 :element-type nil)))
           (list (= (sxhash v) (sxhash (make-array 3 :element-type nil)))
                 (stringp (prin1-to-string v))))",
        "(T T)",
    )]);
}

#[test]
fn methods_on_vectors_and_strings_apply_to_vectors_of_nil() {
    check(&[(
        "(progn
           (defgeneric nil-array-vector (x))
           (defmethod nil-array-vector ((x t)) :other)
           (defmethod nil-array-vector ((x vector)) :vector)
           (defgeneric nil-array-string (x))
           (defmethod nil-array-string ((x t)) :other)
           (defmethod nil-array-string ((x vector)) :vector)
           (defmethod nil-array-string ((x string)) :string)
           (mapcar (lambda (v)
                     (list (nil-array-vector v) (nil-array-string v) (class-name (class-of v))))
                   (list (make-array 0 :element-type nil) (make-array 3 :element-type nil)
                         (make-array 3 :element-type nil :adjustable t)
                         (make-array 3 :element-type nil :fill-pointer 0)
                         (make-array '(1 2) :element-type nil)
                         (make-array 2 :element-type 'bit) (make-array 2))))",
        "((:VECTOR :STRING SIMPLE-STRING) (:VECTOR :STRING SIMPLE-STRING) \
         (:VECTOR :STRING STRING) (:VECTOR :STRING STRING) (:OTHER :OTHER ARRAY) \
         (:VECTOR :VECTOR SIMPLE-BIT-VECTOR) (:VECTOR :VECTOR SIMPLE-VECTOR))",
    )]);
}

#[test]
fn arrays_of_nil_are_literals_of_compiled_code() {
    check(&[(
        "(mapcar (lambda (made)
                   (let ((literal (funcall (compile nil (list 'lambda nil (list 'quote made)))))
                         (evaluated (eval (list 'quote made))))
                     (mapcar (lambda (v)
                               (list (array-element-type v) (array-dimensions v)
                                     (simple-string-p v)))
                             (list literal evaluated))))
                 (list (make-array 0 :element-type nil) (make-array 3 :element-type nil)
                       (make-array '(1 2) :element-type nil)))",
        "(((NIL (0) T) (NIL (0) T)) ((NIL (3) T) (NIL (3) T)) \
         ((NIL (1 2) NIL) (NIL (1 2) NIL)))",
    )]);
}

#[test]
fn concatenate_upgrades_integer_types_beyond_the_machine_word() {
    check(&[(
        "(mapcar (lambda (type)
                   (list (array-element-type (concatenate (list 'vector type) '(1)))
                         (upgraded-array-element-type type)))
                 '((unsigned-byte 128) (signed-byte 129) (mod 36893488147419103232)
                   (integer 0 18446744073709551615) (integer (-1) 18446744073709551615)
                   (integer -18446744073709551615 18446744073709551615)
                   (integer * 18446744073709551616) (integer 18446744073709551616)))",
        "((UNSIGNED-BYTE UNSIGNED-BYTE) (SIGNED-BYTE SIGNED-BYTE) (UNSIGNED-BYTE UNSIGNED-BYTE) \
         (UNSIGNED-BYTE UNSIGNED-BYTE) (UNSIGNED-BYTE UNSIGNED-BYTE) (SIGNED-BYTE SIGNED-BYTE) \
         (SIGNED-BYTE SIGNED-BYTE) (UNSIGNED-BYTE UNSIGNED-BYTE))",
    )]);
}

#[test]
fn concatenate_rejects_malformed_integer_types() {
    check(&[(
        "(mapcar (lambda (type)
                   (handler-case (progn (concatenate (list 'vector type) '(1)) :made)
                     (error () :rejected)))
                 '((unsigned-byte -1) (unsigned-byte foo) (unsigned-byte 8 8) (signed-byte 0)
                   (mod 0) (mod -36893488147419103232)))",
        "(:REJECTED :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    )]);
}

#[test]
fn nothing_can_be_stored_in_an_array_of_nil() {
    let rejected =
        |form: &str| format!("(handler-case (progn {form} :stored) (type-error () :rejected))");
    let forms = [
        "(make-array 1 :element-type nil :initial-element #\\Nul)",
        "(make-array 1 :element-type nil :initial-element nil)",
        "(make-array 1 :element-type nil :initial-contents '(#\\a))",
        "(setf (aref (make-array 1 :element-type nil) 0) #\\a)",
        "(vector-push nil (make-array 1 :element-type nil :fill-pointer 0))",
        "(coerce '(1) '(vector nil))",
        "(concatenate '(vector nil) \"a\")",
    ]
    .map(rejected);
    let cases: Vec<(&str, &str)> = forms
        .iter()
        .map(|form| (form.as_str(), ":REJECTED"))
        .collect();
    check(&cases);
    check(&[(
        "(let ((v (make-array '(1 2) :element-type nil :adjustable t)))
           (adjust-array v '(2 3))
           (list (array-dimensions v) (array-element-type v)))",
        "((2 3) NIL)",
    )]);
}

#[test]
fn element_types_upgrade_by_the_objects_they_name() {
    check(&[(
        "(mapcar #'upgraded-array-element-type
                 '(nil (or) (and bit character) (integer 1 0) (integer 0 (0))
                   (integer 0 (1)) (mod 2) (unsigned-byte 1) (eql 1) (member 0 1)
                   (integer 0 2) (eql 2) (unsigned-byte 8) (mod 9)
                   (integer 0 100000000000000000000000000000000000)
                   (signed-byte 1) fixnum integer (eql -1)
                   (integer -100000000000000000000000000000000000 0)
                   (member #\\a) standard-char (or bit character) symbol float))",
        "(NIL NIL NIL NIL NIL BIT BIT BIT BIT BIT UNSIGNED-BYTE UNSIGNED-BYTE UNSIGNED-BYTE \
         UNSIGNED-BYTE UNSIGNED-BYTE SIGNED-BYTE SIGNED-BYTE SIGNED-BYTE SIGNED-BYTE SIGNED-BYTE \
         CHARACTER CHARACTER T T SINGLE-FLOAT)",
    )]);
}

/// CLHS 15.1.2.1: if T1 is a subtype of T2, then so are their upgraded types.
#[test]
fn upgrading_preserves_the_subtype_relation() {
    check(&[(
        "(let ((types '(nil bit boolean base-char character standard-char t symbol
                        (eql 0) (eql 1) (eql 2) (eql 255) (eql 4294967296) (eql -1)
                        (integer 0 (1)) (integer 0 (2)) (integer 0 (256))
                        (integer -1 (1)) (integer -128 (128)) (integer -4294967296 (4294967296))
                        (unsigned-byte 1) (unsigned-byte 8) (signed-byte 8) (mod 2) (mod 9)
                        fixnum bignum integer unsigned-byte signed-byte rational ratio real
                        float short-float single-float double-float (float 0.0 1.0) complex
                        function sequence list cons atom null (member a b) (member #\\a 1)
                        (or bit character) (or fixnum float) (and integer (not bit)))))
           (loop for a in types append
             (loop for b in types
                   when (and (subtypep a b)
                             (not (subtypep (upgraded-array-element-type a)
                                            (upgraded-array-element-type b))))
                     collect (list a b))))",
        "NIL",
    )]);
}

#[test]
fn an_array_belongs_to_the_type_named_by_its_element_type() {
    check(&[(
        "(loop for type in '(nil bit fixnum (eql 2) (integer 0 1) (integer -1 5) character
                             standard-char single-float double-float (float 0.0) t symbol
                             (not t) (real 1 0) (rational 0 1) (float 1.0 0.0) (cons nil t)
                             (mod 1) (mod 2) (mod 9) (unsigned-byte 1) (signed-byte 8)
                             (double-float 0d0 1d0) (or bit character) (or) (and) (member))
               unless (and (typep (make-array 2 :element-type type) (list 'vector type))
                           (typep (make-array '(1 2) :element-type type)
                                  (list 'simple-array type '(1 2)))
                           (typep (concatenate (list 'vector type)) (list 'vector type)))
                 collect type)",
        "NIL",
    )]);
}

#[test]
fn every_constructor_upgrades_an_element_type_alike() {
    check(&[(
        "(loop for type in '(nil bit fixnum integer (integer 0) (integer 0 (1)) (mod 9)
                             (unsigned-byte 1) (signed-byte 8) character single-float double-float
                             (single-float 0.0 1.0) (double-float 0d0 1d0) (float 1.0 0.0)
                             (not t) (real 1 0) (or bit character) (eql 2) symbol t)
               for made = (array-element-type (make-array 0 :element-type type))
               unless (and (eq made (upgraded-array-element-type type))
                           (eq made (array-element-type (concatenate (list 'vector type)))))
                 collect type)",
        "NIL",
    )]);
}
