//! Integration tests for LOOP clauses.

use ncl_runtime::Runtime;
use ncl_sys::Word;

#[test]
fn loop_conditional_it_works_with_nested_it_in_input() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval("(loop for x in '(it 2) when x collect it)")
        .unwrap_or_else(|error| panic!("LOOP conditional IT: {error}"));
    assert_eq!(runtime.format_result(result), "(COMMON-LISP-USER:IT 2)");
}

#[test]
fn loop_always_and_never_stop_on_their_decisive_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            "(and (loop for value in '(1 2 3) always (> value 0))
                  (not (loop for value in '(1 0 3) always (> value 0)))
                  (loop for value in '(1 2 3) never (= value 0))
                  (not (loop for value in '(1 0 3) never (= value 0))))",
        )
        .unwrap_or_else(|error| panic!("LOOP quantifier evaluation failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn loop_on_applies_the_by_function_to_each_tail() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval("(loop for tail on (quote (1 2 3 4)) by (function cddr) collect (car tail))")
        .unwrap_or_else(|error| panic!("LOOP ON BY: {error}"));
    assert_eq!(runtime.format_result(result), "(1 3)");
}

#[test]
fn loop_parallel_sequence_and_counter() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval("(let ((x '(a b c))) (loop for e in x and i from 0 count (not (eq e (nth i x)))))")
        .unwrap_or_else(|error| panic!("parallel LOOP: {error}"));
    assert_eq!(runtime.format_result(result), "0");
}

#[test]
fn loop_hash_driver_honors_while() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval("(let ((h (make-hash-table))) (setf (gethash 'a h) 1) (loop for k being the hash-keys of h while nil collect k))")
        .unwrap_or_else(|error| panic!("hash iteration: {error}"));
    assert_eq!(runtime.format_result(result), "NIL");
}

#[test]
fn loop_parallel_iterations_preserve_values_and_stop() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(loop for x of-type fixnum in '(1 2) and y of-type fixnum from 0 below 2 collect (list x y))",
            "((1 0) (2 1))",
        ),
        (
            "(loop for x of-type fixnum across #(3 4) and y of-type fixnum = 8 repeat 2 collect (list x y))",
            "((3 8) (4 8))",
        ),
        (
            "(loop for x in nil and y in '(1) finally (return y))",
            "NIL",
        ),
        (
            "(loop for z in '(1 2) for x = 0 then z and y from 0 repeat 2 collect (list z x))",
            "((1 0) (2 2))",
        ),
        (
            "(let ((n 0)) (loop for a from 0 and b from 0 for c from 0 below 1 for x from 0 below (incf n) and y from 0 collect x) n)",
            "1",
        ),
        (
            "(loop for x in '(1 2) and y from 0 for z = nil then x repeat 2 collect (list x z))",
            "((1 NIL) (2 2))",
        ),
        (
            "(loop for x across #(1 2) and y from 0 for z = nil then x repeat 2 collect (list x z))",
            "((1 NIL) (2 2))",
        ),
        (
            "(loop for x on '(1 2) and y from 0 for z = nil then (car x) repeat 2 collect (list (car x) z))",
            "((1 NIL) (2 2))",
        ),
        (
            "(loop for x in '(1) and y from 0 for z = 0 then (error \"unexpected step\") collect x)",
            "(1)",
        ),
        (
            "(let ((n 0)) (loop repeat 1 for x from 0 below (incf n) and y from 0 collect x) n)",
            "1",
        ),
        (
            "(loop for x in '(1 2) and y from 0 while x collect x)",
            "(1 2)",
        ),
        (
            "(loop for x in '(1 2) and y from 0 until (= x 2) collect x)",
            "(1)",
        ),
        (
            "(loop for x = 1 then y and y = 2 then x repeat 3 collect (list x y))",
            "((1 2) (2 1) (1 2))",
        ),
        (
            "(let ((x 8) (y 9)) (loop for x = y and y = x repeat 1 collect (list x y)))",
            "((NIL NIL))",
        ),
        (
            "(let ((a 100)) (loop for a = 5 for x = a and y = a repeat 1 collect (list x y)))",
            "((5 5))",
        ),
        (
            "(loop as a in '(4 5 6) and b from 0 below 2 collect (list a b))",
            "((4 0) (5 1))",
        ),
        (
            "(loop for a across #(1 2 3) and b on '(4 5) collect (list a (car b)))",
            "((1 4) (2 5))",
        ),
        (
            "(loop with x = 1 and y = 2 repeat 1 collect (list x y))",
            "((1 2))",
        ),
        (
            "(loop for x = 1 then 2 for y = 0 then x repeat 2 collect y)",
            "(0 2)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn loop_parallel_rejects_incomplete_clauses() {
    for form in [
        "(loop and x from 0 collect x)",
        "(loop for x and y from 0 collect y)",
        "(loop for x from 0 and)",
        "(loop for x from 0 and for)",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        assert!(runtime.eval(form).is_err(), "{form}");
    }
}

#[test]
fn loop_for_equals_values_stop_at_the_termination_test() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(progn (defun f (x) (loop for i from 0 below 1 for e1 = (aref x i) always e1)) (f \"a\"))",
            "T",
        ),
        (
            "(loop for i from 10 to 35 for c = (char \"0123456789abcdefghijklmnopqrstuvwxyz\" i) when (digit-char-p c) collect c)",
            "NIL",
        ),
        (
            "(let ((n 0)) (loop for i from 0 below 3 for x = (incf n) collect x))",
            "(1 2 3)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn loop_conditional_and_driver_branches_cover_their_clauses() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(let ((out nil)) (loop for x in '(1 2) when (= x 1) do (push :a out) else do (push :b out)) (nreverse out))",
            "(:A :B)",
        ),
        ("(loop for x in '(1 2 3) unless (= x 2) collect x)", "(1 3)"),
        ("(loop for x in '(1 2 3) thereis (and (= x 2) x))", "2"),
        ("(loop for x in '(1 2 3) thereis (and (= x 9) x))", "NIL"),
        (
            "(loop named top for x in '(1 2 3) thereis (and (= x 2) (return-from top :named)))",
            ":NAMED",
        ),
        (
            "(let ((out nil)) (loop for x in '(1 2 3) if (= x 1) do (push x out) else if (= x 2) do (push :two out) else do (push :three out)) (nreverse out))",
            "(1 :TWO :THREE)",
        ),
        ("(loop for i below 3 collect i)", "(0 1 2)"),
        ("(loop for i to 3 collect i)", "(0 1 2 3)"),
        (
            "(loop for x of-type fixnum across #(1 2) collect x)",
            "(1 2)",
        ),
        ("(loop for x in '(1 2 3 4) by #'cddr collect x)", "(1 3)"),
        (
            "(let ((h (make-hash-table))) (setf (gethash 'a h) 1) (loop for k being the hash-keys of h using (hash-value v) collect (list k v)))",
            "((COMMON-LISP-USER:A 1))",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn loop_equals_reassignment_precedes_following_termination_tests() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(let ((l (list 1 2 nil 3))) (loop for x = (pop l) while x collect x))",
            "(1 2)",
        ),
        (
            "(let ((l (list 1 2 nil 3))) (loop for x = (pop l) until (null x) collect x))",
            "(1 2)",
        ),
        (
            "(loop for i from 0 for x = (* i i) while (< x 10) collect x)",
            "(0 1 4 9)",
        ),
        (
            "(loop for i from 0 below 5 for x = (* i i) until (> x 4) sum x)",
            "5",
        ),
        (
            "(let ((l (list (list 1) (list 2) nil))) (loop for (a) = (pop l) while a collect a))",
            "(1 2)",
        ),
        (
            "(let ((l (list 1 2 :eof))) (loop for x = (pop l) until (eq x :eof) collect (+ x 1)))",
            "(2 3)",
        ),
        (
            "(let ((q (list 1 2)) (seen nil)) (loop for x = (pop q) while x do (push (* x 10) seen)) (nreverse seen))",
            "(10 20)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn loop_equals_reassignment_precedes_following_for_clauses() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(loop for i from 0 below 3 for x = (* i i) for s = x then (+ s x) collect s)",
            "(0 1 5)",
        ),
        (
            "(loop for i from 0 below 3 for x = (* i 10) for y = 0 then x collect (list i x y))",
            "((0 0 0) (1 10 10) (2 20 20))",
        ),
        (
            "(let ((n 0)) (loop for x = (incf n) for y = (incf n) then (incf n) repeat 3 collect (list x y)))",
            "((1 2) (3 4) (5 6))",
        ),
        (
            "(let ((n 0)) (loop for x = n for y = (setq n (+ n 10)) then (setq n (+ n 10)) repeat 3 collect (list x y)))",
            "((0 10) (10 20) (20 30))",
        ),
        (
            "(loop for i from 0 below 3 for (a . b) = (cons i (* i 2)) for c = 0 then (+ a b) collect c)",
            "(0 3 6)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn loop_equals_after_a_termination_test_steps_in_place() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(let ((l (list 1 2 3))) (loop while l for x = (pop l) collect x))",
            "(1 2 3)",
        ),
        (
            "(let ((l (list 1))) (loop while l for x = (pop l) collect x))",
            "(1)",
        ),
        (
            "(let ((l (list 1 2 3))) (loop until (null l) for x = (pop l) collect x))",
            "(1 2 3)",
        ),
        (
            "(let ((l (list 1 2 3))) (loop while l for x = (pop l) for s = x then (+ s x) collect s))",
            "(1 3 6)",
        ),
        (
            "(let ((l (list 1 2 3))) (loop while l for x = (pop l) for y = 0 then x collect y))",
            "(0 2 3)",
        ),
        (
            "(let ((l (list (list 1) (list 2)))) (loop while l for (a) = (pop l) collect a))",
            "(1 2)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn for_equals_after_a_driver_steps_behind_its_termination_test() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(loop for p in '(1 2) for n = (1+ p) collect n)", "(2 3)"),
        (
            "(loop for p in '() for n = (error \"stepped\") collect n)",
            "NIL",
        ),
        (
            "(loop for p in '(1 2) for n = p then (* p 10) collect n)",
            "(1 20)",
        ),
        (
            "(loop for p in '(1 2 3) for n = (* p 2) for m = (1+ n) collect m)",
            "(3 5 7)",
        ),
        (
            "(loop for i from 1 to 2 for x = (list i) collect x)",
            "((1) (2))",
        ),
        (
            "(loop for p in '((1 2)) for (a b) = p collect (+ a b))",
            "(3)",
        ),
        (
            "(loop for c across #(1 2) for n = (1+ c) collect n)",
            "(2 3)",
        ),
        (
            "(loop for c across #() for n = (error \"stepped\") collect n)",
            "NIL",
        ),
        (
            "(loop for c across #(1 2) for n = c then (* c 10) collect n)",
            "(1 20)",
        ),
        (
            "(loop for p in '(1 2) for n = (1+ p) and m = 3 collect (list n m))",
            "((2 3) (3 3))",
        ),
        (
            "(loop for i from 1 to 0 for n = (error \"stepped\") collect n)",
            "NIL",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
