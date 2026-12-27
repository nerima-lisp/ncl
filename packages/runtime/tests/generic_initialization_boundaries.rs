use ncl_runtime::Runtime;

fn eval(runtime: &mut Runtime, form: &str) -> String {
    let value = runtime.eval(form).unwrap_or_else(|error| panic!("{form}: {error}"));
    runtime.format_result(value)
}

#[test]
fn initialization_method_errors_reach_the_caller() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(progn (defclass ncl-err-init () ()) (defmethod initialize-instance :after ((x ncl-err-init) &key) (error \"init\")) (handler-case (progn (make-instance 'ncl-err-init) nil) (error () t)))",
        "(progn (defclass ncl-err-shared () ()) (defmethod shared-initialize :after ((x ncl-err-shared) names &key) (error \"shared\")) (handler-case (progn (make-instance 'ncl-err-shared) nil) (error () t)))",
        "(progn (defclass ncl-err-alloc () ()) (defmethod allocate-instance :around ((c (eql (find-class 'ncl-err-alloc))) &key) (error \"allocate\")) (handler-case (progn (make-instance 'ncl-err-alloc) nil) (error () t)))",
        "(progn (defclass ncl-err-default () () (:default-initargs :x (error \"default\"))) (handler-case (progn (make-instance 'ncl-err-default) nil) (error () t)))",
    ] {
        assert_eq!(eval(&mut runtime, form), "T", "{form}");
    }
}

#[test]
fn non_applicable_initialization_keyword_is_rejected() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn (defclass ncl-key-class () ()) (defmethod shared-initialize :after ((x ncl-key-class) (names (eql nil)) &key zz) (declare (ignore zz)) nil) (handler-case (progn (make-instance 'ncl-key-class :zz 1) nil) (program-error () t)))";
    assert_eq!(eval(&mut runtime, form), "T");
}
