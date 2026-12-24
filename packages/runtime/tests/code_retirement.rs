//! Code that is still reachable survives the collections that release the rest.

use ncl_runtime::Runtime;

const PROGRAM: &str = r"
(defvar *kept* nil)
(defun churn (n) (dotimes (i n) (compile nil (list 'lambda '(x) (list '+ 'x i)))))
(dotimes (i 20)
  (push (compile nil (list 'lambda '(x)
          (list 'labels (list (list 'ev '(k) '(if (= k 0) t (od (- k 1)))) (list 'od '(k) '(if (= k 0) nil (ev (- k 1)))))
            (list 'lambda '() (list 'if '(ev x) i (list '- i)))))) *kept*))
(churn 20000)
";

const KEPT: &str = r#"
(format nil "KEPT ~S"
        (mapcar (lambda (f) (list (funcall (funcall f 10)) (funcall (funcall f 11)))) *kept*))
"#;

const SELF: &str = r#"
(defun self () (compile 'self '(lambda () 'new)) (churn 20000) 'old)
(format nil "SELF ~S ~S" (self) (self))
"#;

#[test]
fn closures_and_a_running_redefined_function_survive_code_release()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval(PROGRAM)?;

    let kept = runtime.eval(KEPT)?;
    let expected: Vec<String> = (0..20).rev().map(|i| format!("({i} {})", -i)).collect();
    assert_eq!(
        runtime.format_result(kept),
        format!("\"KEPT ({})\"", expected.join(" "))
    );

    let redefined = runtime.eval(SELF)?;
    assert_eq!(runtime.format_result(redefined), "\"SELF OLD NEW\"");
    Ok(())
}
