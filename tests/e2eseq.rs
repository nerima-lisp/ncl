//! End-to-end tests for Common Lisp sequence functions and edge cases.

#[path = "common/mod.rs"]
mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "The test keeps the registered sequence built-ins and expected results in one coverage table."
)]
fn every_registered_sequence_builtin_runs_through_compiled_code() {
    let cases = [
        ("(atom 1)", "T"),
        ("(consp nil)", "NIL"),
        ("(listp nil)", "T"),
        ("(endp nil)", "T"),
        ("(car '(1 2))", "1"),
        ("(cdr '(1 2))", "(2)"),
        ("(cons 1 2)", "(1 . 2)"),
        ("(progn (let ((x '(1 2))) (rplaca x 9)) 9)", "9"),
        ("(progn (let ((x '(1 . 2))) (rplacd x 3)) 3)", "3"),
        ("(copy-list '(1 2))", "(1 2)"),
        ("(nth 1 '(a b))", "B"),
        ("(nthcdr 1 '(a b))", "(B)"),
        ("(list-length '(a b))", "2"),
        ("(first '(a b))", "A"),
        ("(second '(a b))", "B"),
        ("(third '(a b))", "NIL"),
        ("(fourth '(a b))", "NIL"),
        ("(fifth '(a b))", "NIL"),
        ("(sixth '(a b))", "NIL"),
        ("(seventh '(a b))", "NIL"),
        ("(eighth '(a b))", "NIL"),
        ("(ninth '(a b))", "NIL"),
        ("(tenth '(a b))", "NIL"),
        ("(cadr '(a b))", "B"),
        ("(list 1 2)", "(1 2)"),
        ("(append '(1) '(2))", "(1 2)"),
        ("(nconc (list 1) (list 2))", "(1 2)"),
        ("(list* 1 2 '(3))", "(1 2 3)"),
        ("(concatenate 'list '(1) #(2))", "(1 2)"),
        ("(length #(1 2))", "2"),
        ("(copy-seq '(1 2))", "(1 2)"),
        ("(reverse #(1 2))", "#(2 1)"),
        ("(nreverse '(1 2))", "(2 1)"),
        ("(elt #(a b) 1)", "B"),
        ("(subseq '(a b c) 1 3)", "(B C)"),
        ("(fill (vector 0 0 0) 9 :start 1)", "#(0 9 9)"),
        ("(replace (vector 0 0) '(1 2))", "#(1 2)"),
        ("(find 2 '(1 2 3))", "2"),
        ("(position 2 '(1 2 3))", "1"),
        ("(count 2 '(1 2 2))", "2"),
        ("(search '(2 3) '(1 2 3))", "1"),
        ("(mismatch '(1) '(1 2))", "1"),
        ("(mapcar #'1+ '(1 2))", "(2 3)"),
        ("(mapc #'1+ '(1 2))", "(1 2)"),
        ("(maplist #'car '((1) (2)))", "((1) (2))"),
        ("(mapl #'car '((1) (2)))", "((1) (2))"),
        ("(mapcan (lambda (x) (list x)) '(1 2))", "(1 2)"),
        ("(mapcon (lambda (x) (list (car x))) '(1 2))", "(1 2)"),
        ("(map nil #'1+ '(1 2))", "NIL"),
        ("(map-into (vector 0 0) #'1+ '(1 2))", "#(2 3)"),
        ("(reduce #'+ '(1 2 3))", "6"),
        ("(every #'numberp '(1 2))", "T"),
        ("(some #'numberp '(a 2))", "T"),
        ("(notany #'numberp '(a b))", "T"),
        ("(notevery #'numberp '(1 a))", "T"),
        ("(remove 2 '(1 2 3))", "(1 3)"),
        ("(substitute 9 2 '(1 2 3))", "(1 9 3)"),
        ("(sort (list 2 1) #'<)", "(1 2)"),
        ("(stable-sort (list 2 1) #'<)", "(1 2)"),
        ("(union '(1 2) '(2 3))", "(1 2 3)"),
        ("(intersection '(1 2) '(2 3))", "(2)"),
        ("(set-difference '(1 2) '(2 3))", "(1)"),
        ("(set-exclusive-or '(1 2) '(2 3))", "(1 3)"),
        ("(subsetp '(1) '(1 2))", "T"),
        ("(adjoin 2 '(1))", "(2 1)"),
        ("(assoc 'a '((a . 1)))", "(A . 1)"),
        ("(rassoc 1 '((a . 1)))", "(A . 1)"),
        ("(member 2 '(1 2))", "(2)"),
        ("(equal '(1 2) '(1 2))", "T"),
        ("(equal \"abc\" \"ABC\")", "NIL"),
        ("(equalp \"abc\" \"ABC\")", "T"),
        ("(equalp 1 1.0d0)", "T"),
        ("(getf (list :a 1 :b 2) :b)", "2"),
        ("(getf (list :a 1) :z 99)", "99"),
        ("(copy-tree (list (list 1 2) 3))", "((1 2) 3)"),
        ("(copy-tree '(1 . 2))", "(1 . 2)"),
        ("(find-if #'evenp '(1 3 5 6 7))", "6"),
        ("(find-if-not #'evenp '(2 4 6 7))", "7"),
        ("(position-if #'evenp '(1 3 5 6 7))", "3"),
        ("(position-if-not #'evenp '(2 4 6 7))", "3"),
        ("(count-if #'evenp '(1 2 3 4 5 6))", "3"),
        ("(count-if-not #'evenp '(1 2 3 4 5 6))", "3"),
        ("(remove-if #'evenp '(1 2 3 4 5))", "(1 3 5)"),
        ("(remove-if-not #'evenp '(1 2 3 4 5))", "(2 4)"),
        ("(delete 2 '(1 2 3 2 4))", "(1 3 4)"),
        ("(delete-if #'evenp '(1 2 3 4 5))", "(1 3 5)"),
        ("(delete-if-not #'evenp '(1 2 3 4 5))", "(2 4)"),
        ("(substitute-if 0 #'evenp '(1 2 3 4))", "(1 0 3 0)"),
        ("(substitute-if-not 0 #'evenp '(1 2 3 4))", "(0 2 0 4)"),
        ("(nsubstitute 0 2 '(1 2 3 2 4))", "(1 0 3 0 4)"),
        ("(nsubstitute-if 0 #'evenp '(1 2 3 4))", "(1 0 3 0)"),
        ("(reduce #'+ '(1 2 3 4) :key #'1+)", "14"),
        ("(reduce #'+ '(1 2 3 4) :initial-value 100)", "110"),
        ("(reduce #'- '(1 2 3 4) :from-end t)", "-2"),
        ("(reduce #'+ '(1 2 3 4) :start 1 :end 3)", "5"),
        ("(reduce #'+ '())", "0"),
        ("(reduce #'+ '() :initial-value 5)", "5"),
    ];
    assert_eq!(cases.len(), 97);
    let batch = cases
        .iter()
        .enumerate()
        .map(|(index, (source, expected))| {
            CliEvalCase::new(
                format!("sequence case {index}: {source}"),
                *source,
                *expected,
            )
        })
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&batch);
}

fn assert_sequence_cases(cases: &[(&str, &str)]) {
    let batch = cases
        .iter()
        .map(|(source, expected)| CliEvalCase::new(*source, *source, *expected))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&batch);
}

#[test]
fn map_and_concatenate_resolve_result_type_specifiers() {
    assert_sequence_cases(&[
        ("(map 'list #'identity '(1 2))", "(1 2)"),
        ("(map 'cons #'identity #(1 2))", "(1 2)"),
        ("(map 'null #'identity nil)", "NIL"),
        ("(map 'vector #'1+ '(1 2))", "#(2 3)"),
        ("(map '(vector * 2) #'1+ '(1 2))", "#(2 3)"),
        ("(map '(simple-vector 2) #'1+ '(1 2))", "#(2 3)"),
        ("(map '(simple-array t (*)) #'1+ '(1 2))", "#(2 3)"),
        ("(map 'string #'char-upcase \"ab\")", "\"AB\""),
        ("(map '(simple-base-string *) #'identity '(#\\a))", "\"a\""),
        ("(map '(vector character 1) #'identity '(#\\a))", "\"a\""),
        ("(equal (map 'bit-vector #'identity '(1 0)) #*10)", "T"),
        ("(equal (map '(vector bit) #'identity '(1 0)) #*10)", "T"),
        (
            "(length (map '(vector (unsigned-byte 8)) #'1+ '(1 2)))",
            "2",
        ),
        (
            "(progn (deftype e2eseq-pair () '(vector t 2)) (map 'e2eseq-pair #'1+ '(1 2)))",
            "#(2 3)",
        ),
        ("(concatenate 'simple-vector '(1) #(2))", "#(1 2)"),
        ("(concatenate '(simple-string 2) \"a\" '(#\\b))", "\"ab\""),
        ("(equal (concatenate '(bit-vector *) #*10 '(1)) #*101)", "T"),
    ]);
}

#[test]
fn compound_result_types_resolve_to_a_list_or_a_vector() {
    assert_sequence_cases(&[
        ("(map '(cons) #'identity '(1 2))", "(1 2)"),
        ("(map '(cons t t) #'identity '(1 2))", "(1 2)"),
        ("(map '(cons t list) #'identity '(1 2 3))", "(1 2 3)"),
        (
            "(map '(cons integer (cons integer null)) #'identity '(1 2))",
            "(1 2)",
        ),
        ("(map '(or null cons) #'identity '(1 2))", "(1 2)"),
        ("(map '(or null cons) #'identity nil)", "NIL"),
        ("(map '(and list (not null)) #'identity '(1 2))", "(1 2)"),
        ("(map '(member nil) #'identity nil)", "NIL"),
        ("(map '(eql nil) #'identity nil)", "NIL"),
        (
            "(map '(and vector (satisfies vectorp)) #'identity '(1 2))",
            "#(1 2)",
        ),
        ("(map '(and string (not null)) #'identity '(#\\a))", "\"a\""),
        (
            "(map '(or (vector t 10) (vector t 2)) #'identity '(1 2))",
            "#(1 2)",
        ),
        (
            "(progn (deftype e2eseq-end () 'null) (map '(cons t (cons t e2eseq-end)) #'1+ '(1 2)))",
            "(2 3)",
        ),
        ("(concatenate '(cons t (cons t null)) '(1) #(2))", "(1 2)"),
        ("(concatenate '(or null cons) '(1 2))", "(1 2)"),
        ("(concatenate '(and list (not null)) '(1 2))", "(1 2)"),
    ]);
}

#[test]
fn invalid_result_types_report_the_offending_value() {
    let datum = |form: &str| format!("(handler-case {form} (type-error (c) (type-error-datum c)))");
    let cases = [
        ("(map '(vector * 8) #'identity '(1 2 3))", "3"),
        ("(map 'null #'identity '(1))", "(1)"),
        ("(map 'cons #'identity nil)", "NIL"),
        ("(concatenate '(vector * 3) '(1 2))", "2"),
        ("(merge '(vector * 8) (list 1) (list 2) #'<)", "2"),
        ("(map 'symbol #'identity '(1))", "SYMBOL"),
        ("(concatenate 'fixnum '(1))", "FIXNUM"),
        ("(concatenate 1 #(5))", "1"),
        ("(concatenate 'sequence #(5))", "SEQUENCE"),
        ("(concatenate '(1) #(5))", "1"),
        ("(concatenate '(vector no-such) #(5))", "VECTOR"),
        ("(concatenate '(vector 1) #(5))", "VECTOR"),
        ("(concatenate '(vector * no-size) #(5))", "VECTOR"),
        ("(concatenate '(string -1) #(5))", "STRING"),
        ("(concatenate '(string 1 1) #(5))", "STRING"),
        ("(concatenate '(array * *) #(5))", "ARRAY"),
        ("(concatenate '(array * (1 1)) #(5))", "ARRAY"),
        ("(concatenate '(simple-vector 2) #(5))", "1"),
        ("(map '(cons t t) #'identity nil)", "NIL"),
        ("(map '(cons t (cons t null)) #'identity '(1 2 3))", "3"),
        ("(concatenate '(cons t (cons t null)) '(1))", "1"),
        (
            "(concatenate '(or (vector t 10) (vector t 5)) '(1 2 3 4 5 6))",
            "6",
        ),
        ("(concatenate '(and (vector t 1) (vector t 2)) '(1))", "AND"),
        ("(map '(or list vector) #'identity '(1))", "OR"),
        ("(map '(or list integer) #'identity '(1))", "OR"),
        ("(map '(and integer symbol) #'identity '(1))", "AND"),
        ("(map '(not integer) #'identity '(1))", "NOT"),
    ]
    .map(|(form, expected)| CliEvalCase::new(form, datum(form), expected));
    assert_ncl_eval_cases(&cases);
}

#[test]
fn sequence_functions_accept_every_rank_one_array() {
    assert_sequence_cases(&[
        ("(length (make-array 3 :adjustable t))", "3"),
        ("(length (make-array 3 :fill-pointer 2))", "2"),
        (
            "(length (make-array 3 :element-type 'character :fill-pointer 2))",
            "2",
        ),
        (
            "(elt (make-array 2 :adjustable t :initial-contents '(1 2)) 1)",
            "2",
        ),
        (
            "(subseq (make-array 3 :fill-pointer 2 :initial-contents '(1 2 3)) 1)",
            "#(2)",
        ),
        (
            "(reverse (make-array 2 :element-type 'character :adjustable t :initial-contents \"ab\"))",
            "\"ba\"",
        ),
        (
            "(copy-seq (make-array 3 :fill-pointer 2 :initial-contents '(1 2 3)))",
            "#(1 2)",
        ),
        (
            "(map 'list #'1+ (make-array 3 :fill-pointer 2 :initial-contents '(1 2 3)))",
            "(2 3)",
        ),
        (
            "(remove 1 (make-array 3 :adjustable t :initial-contents '(1 2 1)))",
            "#(2)",
        ),
        (
            "(map 'list #'identity (sort (make-array 3 :adjustable t :initial-contents '(3 1 2)) #'<))",
            "(1 2 3)",
        ),
        ("(sort (copy-seq \"cab\") #'char<)", "\"abc\""),
        ("(stable-sort (copy-seq \"cab\") #'char<)", "\"abc\""),
        (
            "(map 'list #'identity (sort (make-array 3 :fill-pointer 2 :initial-contents '(3 2 1)) #'<))",
            "(2 3)",
        ),
        (
            "(let ((s (copy-seq \"xcab\"))) (sort (make-array 3 :element-type 'character :displaced-to s :displaced-index-offset 1) #'char<) s)",
            "\"xabc\"",
        ),
        (
            "(length (make-array 2 :displaced-to #(1 2 3) :displaced-index-offset 1))",
            "2",
        ),
        (
            "(let ((a (make-array 4 :fill-pointer 1 :initial-element 0))) (map-into a #'1+ '(1 2)) (list (map 'list #'identity a) (fill-pointer a)))",
            "((2 3) 2)",
        ),
        (
            "(handler-case (length (make-array '(2 2))) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]);
}

#[test]
fn fill_rejects_unknown_keywords_unless_the_first_allow_other_keys_is_true() {
    assert_ncl_eval_cases(&[
        CliEvalCase::new(
            "unknown keyword",
            "(handler-case (fill (vector 0) 1 :bad t :allow-other-keys nil :allow-other-keys t) (program-error () :rejected))",
            ":REJECTED",
        ),
        CliEvalCase::new(
            "allowed unknown keyword",
            "(fill (vector 0) 1 :bad t :allow-other-keys t :allow-other-keys nil)",
            "#(1)",
        ),
    ]);
}

fn assert_pairs(cases: &[(&str, &str)]) {
    let cases = cases
        .iter()
        .map(|(source, expected)| CliEvalCase::new(*source, *source, *expected))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

#[test]
fn count_bounds_nsubstitute_merge_and_delete_duplicates() {
    assert_pairs(&[
        ("(substitute-if 9 #'evenp '(1 2 3 4) :count 0)", "(1 2 3 4)"),
        (
            "(substitute-if-not 9 #'evenp '(1 2 3) :count -1)",
            "(1 2 3)",
        ),
        ("(let ((x (list 1 2 1))) (nsubstitute 9 1 x) x)", "(9 2 9)"),
        (
            "(let ((x (list 1 2 3 4))) (nsubstitute-if 9 #'evenp x :count 1) x)",
            "(1 9 3 4)",
        ),
        (
            "(let ((x (vector 1 2 3))) (nsubstitute-if-not 9 #'evenp x :from-end t :count 1) x)",
            "#(1 2 9)",
        ),
        ("(merge 'list (list 1 3 5) (list 2 4) #'<)", "(1 2 3 4 5)"),
        ("(merge 'vector #(1 3) '(2) #'<)", "#(1 2 3)"),
        (
            "(merge 'list (list 12) (list 11) #'< :key (lambda (x) (floor x 10)))",
            "(12 11)",
        ),
        ("(delete-duplicates (list 1 2 1))", "(2 1)"),
    ]);
}

#[test]
fn leftmost_keyword_wins_and_nil_bounds_mean_the_end() {
    assert_pairs(&[
        (
            "(find-if #'evenp '(1 2 3 4 5) :key #'identity :key #'1+)",
            "2",
        ),
        ("(count 1 '(1 1 1) :start 2 :start 0)", "1"),
        ("(reduce #'+ '(1 2 3) :start 1 :start 0)", "5"),
        ("(fill (list 1 2 3 4) 9 :start 1 :end nil)", "(1 9 9 9)"),
        ("(find 1 '(1) :bad t :allow-other-keys t)", "1"),
    ]);
}

#[test]
fn malformed_builtin_calls_signal_program_errors() {
    let cases = [
        "(cons 1)",
        "(position 1)",
        "(subseq '(1))",
        "(remove 1 nil :key)",
        "(find 1 '(1) :bad t)",
        "(find-if #'evenp nil :test #'eq)",
        "(count 1 nil :count 1)",
        "(mapcar #'car)",
        "(merge 'list nil nil)",
        "(fill (list 1) 0 :bad 1)",
        "(replace (list 1) (list 2) :bad 1)",
        "(member-if #'evenp nil :test #'eq)",
        "(union nil nil :bad 1)",
        "(subst-if 1 #'evenp nil :test #'eq)",
        "(sort (list 1) #'< :bad 1)",
        "(make-list 1 :bad 1)",
    ]
    .map(|form| format!("(handler-case {form} (program-error () 1))"));
    assert_pairs(&cases.each_ref().map(|form| (form.as_str(), "1")));
}

#[test]
fn invalid_sequence_arguments_signal_errors() {
    let cases = [
        "(fill 5 0)",
        "(fill (cons 1 2) 0)",
        "(fill (list 1) 0 :start 'a)",
        "(fill (list 1) 0 :end 'a)",
        "(fill (list 1) 0 :start -1)",
        "(fill (list 1) 0 :start 2)",
        "(fill (make-string 1) 5)",
        "(replace 5 (list 1))",
        "(replace (list 1) 5)",
        "(replace (list 1) (list 2) :start1 'a)",
        "(replace (list 1) (list 2) :end1 'a)",
        "(replace (list 1) (list 2) :start2 'a)",
        "(replace (list 1) (list 2) :end2 'a)",
        "(replace (list 1) (list 2) :start1 5)",
        "(replace (list 1) (list 2) :start2 5)",
        "(replace (make-string 1) (list 5))",
        "(mapcar 5 (list 1))",
        "(mapcar (function car) 5)",
        "(mapc 5 (list 1))",
        "(mapc (function car) 5)",
        "(maplist 5 (list 1))",
        "(mapcan 5 (list 1))",
        "(map 'list 5 (list 1))",
        "(map 5 (function car) (list 1))",
        "(map 'list (function car) 5)",
        "(map nil (function car) (list 1))",
        "(every 5 (list 1))",
        "(every (function car) 5)",
        "(some (function car) (list 1))",
        "(map-into (list 1) 5)",
        "(map-into (list 1) (function car) 5)",
        "(map-into 5 (function car))",
        "(sort 5 (function <))",
        "(sort (list 2 1) 5)",
        "(stable-sort 5 (function <))",
        "(union 5 nil)",
        "(union nil 5)",
        "(merge 'list 5 nil (function <))",
        "(merge 'list nil 5 (function <))",
        "(merge 5 nil nil (function <))",
        "(merge 'list (list 2) (list 1) 5)",
        "(merge 'list nil nil (function <) :bad 1)",
        "(nsubstitute 1 2 5)",
        "(nsubstitute 5 #\\a (make-string 1 :initial-element #\\a))",
        "(nsubstitute-if 1 5 (list 1))",
        "(nsubstitute-if-not 1 (function evenp) 5)",
    ]
    .map(|form| format!("(handler-case {form} (error () 1))"));
    let cases = cases
        .iter()
        .map(|source| CliEvalCase::new(source, source, "1"))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

#[test]
fn destructive_selection_and_merge_follow_non_simple_vectors() {
    let cases = [
        (
            "(let ((v (make-array 4 :fill-pointer 3 :initial-element 1))) (nsubstitute 2 1 v) (list (aref v 0) (aref v 2) (aref v 3)))",
            "(2 2 1)",
        ),
        (
            "(aref (nsubstitute-if 2 (lambda (x) (= x 1)) (make-array 2 :adjustable t :initial-element 1)) 1)",
            "2",
        ),
        (
            "(let* ((base (make-array 4 :initial-element 1)) (view (make-array 2 :displaced-to base :displaced-index-offset 1))) (nsubstitute 2 1 view) (list (aref base 0) (aref base 1) (aref base 2) (aref base 3)))",
            "(1 2 2 1)",
        ),
        (
            "(let ((s (make-string 2 :initial-element #\\a))) (nsubstitute #\\b #\\a s) s)",
            "\"bb\"",
        ),
        (
            "(merge 'list (make-array 3 :fill-pointer 2 :initial-contents '(1 3 9)) (list 2) #'<)",
            "(1 2 3)",
        ),
    ]
    .map(|(source, expected)| CliEvalCase::new(source, source, expected));
    assert_ncl_eval_cases(&cases);
}

#[test]
fn make_sequence_accepts_class_objects() {
    assert_pairs(&[
        (
            "(make-sequence (find-class 'list) 2 :initial-element 'x)",
            "(X X)",
        ),
        (
            "(make-sequence (class-of \"ab\") 2 :initial-element #\\a)",
            "\"aa\"",
        ),
        ("(length (make-sequence (class-of #*01) 3))", "3"),
        (
            "(handler-case (make-sequence (find-class 'integer) 0) (type-error (c) (type-error-datum c)))",
            "INTEGER",
        ),
        (
            "(progn (defclass seq-class () ()) (handler-case (make-sequence (find-class 'seq-class) 0) (type-error (c) (type-error-datum c))))",
            "SEQ-CLASS",
        ),
    ]);
}
