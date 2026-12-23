//! Temporary diagnostic for the nightly random tester; removed before landing.

use ncl_runtime::Runtime;

const FORMS: &[&str] = &[
    "(defparameter *d* #(10 5 40))",
    "(length *d*)",
    "(copy-seq *d*)",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) v)",
    "(let ((n 3)) (let ((v (make-array n))) (loop for i from 0 below n do (setf (aref v i) (1+ (min (random 100) (random 100))))) v))",
    "(let ((v (vector 1 2 3))) (incf (aref v 1) (aref v 0)) v)",
    "(defun cumulate (vec) (loop for i from 1 below (length vec) do (incf (aref vec i) (aref vec (1- i)))) vec)",
    "(cumulate (vector 1 2 3))",
    "(eval-when (:compile-toplevel :load-toplevel :execute) (defun cumulate2 (vec) (loop for i from 1 below (length vec) do (incf (aref vec i) (aref vec (1- i)))) vec))",
    "(cumulate2 (copy-seq #(10 5 40)))",
    "(defparameter *c* (cumulate (copy-seq #(10 5 40))))",
    "(eval-when (:compile-toplevel :load-toplevel :execute) (defmacro wp (&body forms) (let ((len (gensym \"LEN\")) (vec (gensym \"VEC\"))) `(let* ((,len (length *d*)) (,vec (make-array ,len))) (loop for i from 0 below ,len do (setf (aref ,vec i) (1+ (min (random 100) (random 100))))) (setq ,vec (cumulate ,vec)) (let ((*c* ,vec)) ,@forms)))))",
    "(macroexpand-1 '(wp 1))",
    "(wp 1)",
];

#[test]
fn report_every_probe_form() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let mut report = String::new();
    for form in FORMS {
        let line = match runtime.eval(form) {
            Ok(value) => format!("OK {form} => {}\n", runtime.format_result(value)),
            Err(error) => format!("ERR {form} => {error}\n"),
        };
        report.push_str(&line);
    }
    panic!("\n{report}");
}
