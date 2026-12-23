//! Temporary diagnostic for the nightly random tester; removed before landing.

use ncl_runtime::Runtime;

const FORMS: &[&str] = &[
    "(defun cumulate (vec) (loop for i from 1 below (length vec) do (incf (aref vec i) (aref vec (1- i)))) vec)",
    "(defun ident (x) x)",
    "(defparameter *c* 0)",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) (cumulate v))",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) (ident v))",
    "(let ((v (make-array 3))) (setf (aref v 0) 1) (setf (aref v 1) 2) (setf (aref v 2) 3) (cumulate v))",
    "(let ((v (vector 1 2 3))) (setq v (cumulate v)) v)",
    "(let ((v (vector 1 2 3))) (let ((*c* v)) 1))",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) (setq v 5) v)",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) (let ((*c* v)) *c*))",
    "(let* ((n 3) (v (make-array n))) (loop for i from 0 below 3 do (setf (aref v i) (1+ i))) v)",
    "(let ((v (make-array 3))) (loop for i from 0 below 3 do (setf (aref v i) 7)) (aref v 0))",
    "(let ((v (make-array 3))) (dotimes (i 3) (setf (aref v i) (1+ i))) (cumulate v))",
    "(let ((v (make-array 3))) (block nil (tagbody (setf (aref v 0) 1))) (ident v))",
    "(let ((v 1)) (block nil (tagbody (ident v))) (ident v))",
    "(let ((v 1)) (loop for i from 0 below 3 do (ident i)) (ident v))",
    "(let ((v 1)) (loop for i from 0 below 3 do (ident i)) v)",
    "(let ((v 1) (w 2)) (loop for i from 0 below 3 do (ident v)) w)",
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
