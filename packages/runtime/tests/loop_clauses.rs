//! LOOP clauses checked against the values ANSI CL (and SBCL) give.

use ncl_runtime::Runtime;

fn check(cases: &[(&str, &str)]) {
    let mut failures = Vec::new();
    for &(form, expected) in cases {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        let actual = match runtime.eval(form) {
            Ok(value) => runtime.format_result(value),
            Err(error) => format!("error: {error}"),
        };
        if actual != expected {
            failures.push(format!(
                "{form}\n  expected {expected}\n  actual   {actual}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn ing_spellings_and_collecting_it() {
    check(&[
        (
            "(loop for x in '((1) (2)) nconcing (list (car x)))",
            "(1 2)",
        ),
        ("(loop for x in '(1 2) collecting x)", "(1 2)"),
        ("(loop for x in '((1) (2)) appending x)", "(1 2)"),
        ("(loop for x in '(1 nil 2) counting x)", "2"),
        ("(loop for x in '(1 2) summing x)", "3"),
        ("(loop for x in '(1 2) maximizing x)", "2"),
        ("(loop for x in '(1 2) minimizing x)", "1"),
        (
            "(let ((s 0)) (loop for x in '(1 2) doing (setq s (+ s x))) s)",
            "3",
        ),
        ("(loop for x in '(1 nil 2) when x collecting it)", "(1 2)"),
        ("(loop for x in '(nil 7) when x return it)", "7"),
    ]);
}

#[test]
fn accumulation_types_and_type_defaults() {
    check(&[
        ("(loop for i from 1 to 4 sum i of-type fixnum)", "10"),
        ("(loop for i from 1 to 4 count i fixnum)", "4"),
        ("(loop for i from 1 to 4 maximize i of-type fixnum)", "4"),
        (
            "(loop for i from 1 to 2 sum i into s of-type fixnum finally (return s))",
            "3",
        ),
        (
            "(loop with c of-type character repeat 1 collect (characterp c))",
            "(T)",
        ),
        (
            "(loop with s of-type string repeat 1 collect (length s))",
            "(0)",
        ),
    ]);
}

#[test]
fn type_defaults_expand_deftype_names() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for definition in [
        "(deftype ub8 () '(unsigned-byte 8))",
        "(deftype octet () 'ub8)",
        "(deftype ub (n) `(unsigned-byte ,n))",
        "(deftype label () 'string)",
    ] {
        runtime
            .eval(definition)
            .unwrap_or_else(|error| panic!("{definition}: {error}"));
    }
    for (form, expected) in [
        (
            "(loop for i of-type ub8 from 0 below 3 collect i)",
            "(0 1 2)",
        ),
        ("(loop for i of-type ub8 across #(7 8) collect i)", "(7 8)"),
        ("(loop for i of-type octet in '(1 2) collect i)", "(1 2)"),
        (
            "(loop with x of-type (ub 8) repeat 1 collect (typep x '(unsigned-byte 8)))",
            "(T)",
        ),
        (
            "(loop with x of-type (or ub8 string) repeat 1 collect (typep x '(or (unsigned-byte 8) string)))",
            "(T)",
        ),
        (
            "(loop with s of-type label repeat 1 collect (stringp s))",
            "(T)",
        ),
        ("(loop for i in '(1 2) sum i of-type octet)", "3"),
        (
            "(loop for (a b) of-type ub8 in '((1 2) (3 4)) collect (+ a b))",
            "(3 7)",
        ),
    ] {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}

#[test]
fn clause_forms_can_leave_the_loop_block() {
    check(&[
        (
            "(loop named foo for x in '(a b c) always (return-from foo 'good))",
            "GOOD",
        ),
        (
            "(loop named foo with a = (return-from foo 1) repeat 1)",
            "1",
        ),
        (
            "(loop named foo for i from (return-from foo 2) repeat 1)",
            "2",
        ),
        (
            "(loop named foo for x in (return-from foo 3) collect x)",
            "3",
        ),
        ("(loop for x in '(1 2) do (return x))", "1"),
        (
            "(loop named foo for x in '(a b) collect (return-from foo 'good))",
            "GOOD",
        ),
        (
            "(loop named foo for x in '(a b) sum (return-from foo 4))",
            "4",
        ),
        (
            "(loop named foo for x in '(a b) until (return-from foo 5))",
            "5",
        ),
        (
            "(loop named foo for x in '(a b) while (return-from foo 6))",
            "6",
        ),
        (
            "(loop for a being the hash-keys of (return 7) return 8)",
            "7",
        ),
        ("(loop for a being the symbols of (return 9) return 8)", "9"),
    ]);
}

#[test]
fn into_variables_are_readable_in_order() {
    check(&[
        (
            "(loop for x in '(1 2 3) collect x into foo finally (return foo))",
            "(1 2 3)",
        ),
        (
            "(loop for x in '((1 2) (3)) append x into foo finally (return foo))",
            "(1 2 3)",
        ),
        (
            "(loop for i from 1 to 3 collect i into a collect a)",
            "((1 2 3) (1 2 3) (1 2 3))",
        ),
        (
            "(loop for x in '(1 2) collect x into foo collect x into foo finally (return foo))",
            "(1 1 2 2)",
        ),
        ("(let ((l (list 1 2))) (loop repeat 2 append l) l)", "(1 2)"),
        (
            "(let ((foo 20)) (list (loop for x in '(3 8) maximize x into foo finally (return foo)) foo))",
            "(8 20)",
        ),
        (
            "(let ((x 20)) (list (loop for x in '(3 8) do (return x)) x))",
            "(3 20)",
        ),
    ]);
}

#[test]
fn clauses_without_into_share_one_value() {
    check(&[
        ("(loop for i from 1 to 10 minimize i maximize (- i))", "1"),
        (
            "(loop for x in '(1 2 3) when (evenp x) collect x else collect (- x))",
            "(-1 2 -3)",
        ),
        (
            "(loop for x in '(1 2) collect x nconc (list x))",
            "(1 1 2 2)",
        ),
        ("(loop for x in '(1 2) count x sum x)", "5"),
        (
            "(loop for x in '(1 2 3) unless (= x 2) collect x and collect x)",
            "(1 1 3 3)",
        ),
    ]);
}

#[test]
fn hash_table_and_package_clauses_are_ordinary_drivers() {
    check(&[
        (
            "(let ((h (make-hash-table))) (setf (gethash '(1 . 2) h) 3) (loop for (u . v) being the hash-keys of h collect (list u v)))",
            "((1 2))",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) '(2 3)) (loop for (a b) being the hash-values of h using (hash-key k) collect (list k a b)))",
            "((1 2 3))",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h for v = 5 collect (list k v)))",
            "((1 5))",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h and i from 0 collect (list k i)))",
            "((1 0))",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for x in '(a b) for v being the hash-values of h collect v))",
            "(2)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being each hash-key in h collect k))",
            "(1)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for v being the hash-values in h count v))",
            "1",
        ),
        (
            "(loop for x across #((1 2) (3 4)) for (a b) = x collect (+ a b))",
            "(3 7)",
        ),
        (
            "(loop for (a b) across #((1 2) (3 4)) collect (+ a b))",
            "(3 7)",
        ),
    ]);
}

#[test]
fn across_reads_any_vector_up_to_its_fill_pointer() {
    check(&[
        (
            "(loop for e across (make-array 2 :initial-contents '(1 2) :adjustable t) collect e)",
            "(1 2)",
        ),
        (
            "(loop for e across (make-array 3 :initial-contents '(1 2 3) :fill-pointer 2) collect e)",
            "(1 2)",
        ),
    ]);
}

#[test]
fn loop_finish_runs_the_epilogue() {
    check(&[
        (
            "(loop for i from 1 to 5 when (= i 3) do (loop-finish) end collect i)",
            "(1 2)",
        ),
        ("(loop do (loop-finish) finally (return 4))", "4"),
        (
            "(loop for i from 1 to 2 collect (loop for j from 1 to 5 when (> j i) do (loop-finish) end sum j))",
            "(1 3)",
        ),
        (
            "(loop for i from 1 to 9 do (loop repeat 3 do (loop-finish)) when (= i 3) do (loop-finish) end collect i)",
            "(1 2)",
        ),
    ]);
}

#[test]
fn for_nil_iterates_without_binding() {
    check(&[
        ("(loop for nil from 1 to 4 collect 1)", "(1 1 1 1)"),
        ("(loop for nil in '(a b) collect 1)", "(1 1)"),
        ("(let ((n 0)) (loop for nil = (incf n) repeat 2) n)", "3"),
    ]);
}

#[test]
fn arithmetic_bounds_are_evaluated_once_in_written_order() {
    check(&[
        (
            "(let ((n 0)) (loop for x from (incf n) to (+ n 9) by (incf n) collect x))",
            "(1 3 5 7 9)",
        ),
        (
            "(let ((n 0)) (loop for x to (incf n) from (incf n) collect x))",
            "NIL",
        ),
        (
            "(let ((n 0)) (loop for x in '(1 2 3 4) by (progn (incf n) #'cddr) collect x into r finally (return (list r n))))",
            "((1 3) 1)",
        ),
        ("(loop for i from 1 to 3 finally (return i))", "4"),
    ]);
}

#[test]
fn termination_tests_run_where_they_are_written() {
    check(&[
        ("(loop for i in '(a b c) collect i until t)", "(A)"),
        ("(loop for i in '(1 2 3) collect i while (< i 2))", "(1 2)"),
        (
            "(loop for x in '(1 2 3) collecting x until (= x 2) collecting (- x))",
            "(1 -1 2)",
        ),
        (
            "(let ((x 0)) (loop initially (setq x 2) until t finally (return x)))",
            "2",
        ),
        (
            "(loop for x in '(1 2) with y = x collect (list x y))",
            "((1 NIL) (2 NIL))",
        ),
        (
            "(let (a) (loop for x in '(1) initially (setq a x) finally (return a)))",
            "NIL",
        ),
        ("(loop for x on '(1 2 . 3) collect (car x))", "(1 2)"),
    ]);
}

#[test]
fn then_forms_step_before_the_next_termination_test() {
    check(&[
        (
            "(loop for i from 0 below 1 for e = #\\a then (char \"\" i) always e)",
            "T",
        ),
        (
            "(loop for x in '(a b) and y = x collect (list x y))",
            "((A NIL) (B A))",
        ),
        (
            "(loop for x in '((1 2)) for y = x and z from 0 collect (list y z))",
            "(((1 2) 0))",
        ),
        (
            "(loop for a from 1 to 3 and b = 0 then a collect (list a b))",
            "((1 0) (2 1) (3 2))",
        ),
    ]);
}

#[test]
fn a_finished_arithmetic_clause_lets_its_parallel_group_step() {
    check(&[
        (
            "(loop for x in '(a b c d) and i from 1 to 2 finally (return (list i x)))",
            "(3 C)",
        ),
        (
            "(loop for x across #(a b c d) and i from 1 to 2 finally (return (list i x)))",
            "(3 C)",
        ),
        (
            "(loop for x on '(a b c d) and i from 1 to 2 finally (return (list i x)))",
            "(3 (C D))",
        ),
        (
            "(loop for x in '(a b c d) and y = 0 then (1+ y) and i from 1 to 2 finally (return (list i x y)))",
            "(3 C 2)",
        ),
        (
            "(loop for (u v) in '((1 2) (3 4) (5 6)) and i below 2 finally (return (list i u v)))",
            "(2 5 6)",
        ),
        (
            "(loop for x in '(a b c d) and y in '(1 2 3) and i from 1 to 2 finally (return (list i x y)))",
            "(3 C 3)",
        ),
        (
            "(loop for i from 1 to 2 and x in '(a b c d) finally (return (list i x)))",
            "(3 C)",
        ),
        (
            "(loop for x in '(a b c) and y in '(1 2) finally (return (list x y)))",
            "(B 2)",
        ),
    ]);
}

#[test]
fn repeated_variables_and_incompatible_accumulations_are_program_errors() {
    for form in [
        "(loop with x = 1 with x = 2 return x)",
        "(loop for x in '(1) collect x into x)",
        "(loop for x from 1 to 2 for x from 1 to 2 collect x)",
        "(loop for (a . a) in '((1 . 2)) collect a)",
        "(loop for x in '(1) sum x into y collect x into y)",
        "(loop for x in '(1) collect x sum x)",
        "(loop for x in '(1) collect x thereis x)",
    ] {
        check(&[(
            &format!("(handler-case (eval '{form}) (program-error () :program-error))"),
            ":PROGRAM-ERROR",
        )]);
    }
}

#[test]
fn across_reads_the_length_once_before_the_loop_starts() {
    check(&[
        (
            "(let ((v (make-array 4 :fill-pointer 1 :initial-contents '(1 2 3 4)))) (loop for x across v do (vector-push 9 v) collect x))",
            "(1)",
        ),
        (
            "(let ((v (make-array 4 :fill-pointer 1 :initial-contents '(1 2 3 4)))) (loop for x across v initially (vector-push 9 v) collect x))",
            "(1)",
        ),
    ]);
}

#[test]
fn a_parallel_group_stops_before_stepping_past_an_exhausted_sequence() {
    check(&[
        (
            "(loop for x in '(a b) and i from 5 to 2 finally (return (list i x)))",
            "(5 A)",
        ),
        (
            "(let ((n 0)) (list (loop for x in '(a b) and y = (incf n) collect y) n))",
            "((1 2) 2)",
        ),
        (
            "(let ((n 0)) (list (loop for y = (incf n) and x in '(a b) collect y) n))",
            "((1 2) 2)",
        ),
        (
            "(let ((n 0)) (list (loop for x in '() and y = (incf n) collect y) n))",
            "(NIL 0)",
        ),
        (
            "(let ((n 0)) (list (loop for x across #(a b) and y = (incf n) collect y) n))",
            "((1 2) 2)",
        ),
        (
            "(let ((n 0)) (list (loop for (x) on '(a b) and y = (incf n) collect y) n))",
            "((1 2) 2)",
        ),
        (
            "(let ((n 0)) (list (loop for x in '(a b) and y = 0 then (incf n) collect y) n))",
            "((0 1) 1)",
        ),
        (
            "(let ((n 0)) (list (loop for x in '(a b) and (y) = (list (incf n)) collect y) n))",
            "((1 2) 2)",
        ),
        (
            "(loop for i from 1 to 5 and x in '(a b) finally (return (list i x)))",
            "(2 B)",
        ),
        (
            "(loop for x across #(a b) and i from 1 finally (return (list i x)))",
            "(2 B)",
        ),
        (
            "(loop for x in '(a b) and y on '(1 2) and z = 0 then (1+ z) finally (return (list x y z)))",
            "(B (2) 1)",
        ),
    ]);
}

#[test]
fn clauses_tested_after_the_step_let_their_parallel_group_step() {
    check(&[
        (
            "(let ((n 0)) (list (loop for x on '(a b) and y = (incf n) collect y) n))",
            "((1 2) 3)",
        ),
        (
            "(let ((n 0)) (list (loop for x on '() and y = (incf n) collect y) n))",
            "(NIL 1)",
        ),
        (
            "(let ((n 0)) (list (loop for i from 1 to 2 and y = (incf n) collect y) n))",
            "((1 2) 3)",
        ),
        (
            "(let ((h (make-hash-table)) (n 0)) (setf (gethash 1 h) 2) (list (loop for k being the hash-keys of h and y = (incf n) collect (list k y)) n))",
            "(((1 1)) 2)",
        ),
        (
            "(let ((h (make-hash-table)) (n 0)) (setf (gethash 1 h) 2) (list (loop for k of-type fixnum being the hash-keys of h and y = (incf n) collect (list k y)) n))",
            "(((1 1)) 2)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h and i from 5 to 2 finally (return (list i k))))",
            "(5 1)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for i from 5 to 2 and k being the hash-keys of h finally (return (list i k))))",
            "(5 NIL)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h using (hash-value v) and i from 1 to 5 finally (return (list i k v))))",
            "(2 NIL NIL)",
        ),
        (
            "(let ((p (make-package \"LOOP-EMPTY\" :use nil)) (n 0)) (loop for s being the present-symbols of p and y = (incf n) collect y) n)",
            "1",
        ),
    ]);
}

#[test]
fn on_steps_a_simple_variable_through_the_tails_itself() {
    check(&[
        ("(loop for x on '(a b) finally (return x))", "NIL"),
        (
            "(loop for x on '(1 2) and y = x collect (list x y))",
            "(((1 2) (1 2)) ((2) (1 2)))",
        ),
        (
            "(loop for x on '(1 2) with y = x collect y)",
            "((1 2) (1 2))",
        ),
    ]);
}

#[test]
fn for_equals_takes_its_first_value_after_the_clauses_before_it() {
    check(&[
        (
            "(loop for p in '(1 2) for a = (1+ p) and b = 0 collect (list a b))",
            "((2 0) (3 0))",
        ),
        (
            "(loop for p in '() for a = (error \"evaluated\") and b = 0 collect (list a b))",
            "NIL",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h for v = (1+ k) collect v))",
            "(2)",
        ),
        (
            "(let ((h (make-hash-table))) (setf (gethash 1 h) 2) (loop for k being the hash-keys of h for v = (1+ k) then (- k) collect v))",
            "(2)",
        ),
        (
            "(loop for i from 1 to 0 for x = (error \"evaluated\") collect x)",
            "NIL",
        ),
        (
            "(loop repeat 0 for x = (error \"evaluated\") collect x)",
            "NIL",
        ),
    ]);
}

#[test]
fn a_type_without_a_known_default_is_accepted_for_an_assigned_variable() {
    check(&[
        (
            "(loop for f of-type function in (list #'car #'cdr) collect (funcall f '(1 2)))",
            "(1 (2))",
        ),
        (
            "(loop for f of-type function = #'car repeat 1 collect (funcall f '(1 2)))",
            "(1)",
        ),
        (
            "(loop for (f x) of-type (function t) in (list (list #'car '(1 2)) (list #'cdr '(3 4))) collect (funcall f x))",
            "(1 (4))",
        ),
        (
            "(loop with (f g) of-type function = (list #'car #'cdr) repeat 1 collect (list (funcall f '(1 2)) (funcall g '(1 2))))",
            "((1 (2)))",
        ),
        (
            "(loop for i of-type (integer 5 10) in '(5 6) collect i)",
            "(5 6)",
        ),
        (
            "(loop for f of-type function in '() finally (return f))",
            "NIL",
        ),
    ]);
}

#[test]
fn a_total_starts_at_zero_when_its_type_excludes_zero() {
    check(&[
        (
            "(loop for i from 1 to 4 sum (complex i (1+ i)) of-type complex)",
            "#C(10 14)",
        ),
        ("(loop for i in '(5 1) sum i of-type (integer 5 10))", "6"),
        (
            "(loop for i in '(1 2) count i into n of-type (integer 1 *) finally (return n))",
            "2",
        ),
        ("(loop for i in '() sum i of-type complex)", "0"),
    ]);
}

#[test]
fn a_with_variable_that_keeps_its_default_needs_a_value_of_its_type() {
    for form in [
        "(loop with f of-type function return f)",
        "(loop with (f g) of-type function return f)",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        assert!(runtime.eval(form).is_err(), "{form}");
    }
}
