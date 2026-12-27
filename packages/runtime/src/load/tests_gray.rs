use std::cell::Cell;
use std::rc::Rc;

use crate::{Runtime, RuntimeError, RuntimeOptions};

fn start() -> Runtime {
    Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"))
}

fn assert_true(runtime: &mut Runtime, source: &str) {
    let value = runtime
        .eval(&format!("(if {source} 1 0)"))
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1), "{source}");
}

#[test]
fn boot_and_unrelated_forms_leave_the_definitions_unloaded() {
    let mut runtime = start();
    assert!(runtime.object.gray_protocol_unloaded());
    runtime
        .eval("(defclass bare () ())")
        .unwrap_or_else(|error| panic!("defclass: {error}"));
    for source in [
        "(find-package \"NCL-GRAY\")",
        "(not (streamp (make-instance 'bare)))",
        "(streamp (make-string-output-stream))",
        "(eq (find-symbol \"CAR\" \"COMMON-LISP\") 'car)",
    ] {
        assert_true(&mut runtime, source);
        assert!(runtime.object.gray_protocol_unloaded(), "{source}");
    }
}

#[test]
fn every_first_use_finds_the_complete_protocol() {
    for source in [
        "(fboundp 'ncl-gray:stream-read-char)",
        "(equal (multiple-value-list (find-symbol \"STREAM-READ-CHAR\" \"NCL-GRAY\"))
                (list (read-from-string \"ncl-gray:stream-read-char\") :external))",
        "(let ((count 0))
           (do-external-symbols (symbol \"NCL-GRAY\") (setq count (+ count 1)))
           (eql count 34))",
        "(let ((*package* (find-package \"NCL-GRAY\")))
           (fboundp (find-symbol \"STREAM-WRITE-CHAR\")))",
        "(progn (defpackage \"GRAY-USER\" (:use \"COMMON-LISP\" \"NCL-GRAY\"))
                (let ((*package* (find-package \"GRAY-USER\")))
                  (find-class (read-from-string \"fundamental-stream\"))))",
        "(let ((symbols (mapcar (lambda (name) (find-symbol name \"NCL-GRAY\"))
                                (list \"STREAM-READ-CHAR\" \"STREAM-READ-BYTE\"))))
           (and (fboundp (car symbols)) (fboundp (car (cdr symbols)))))",
        "(find-all-symbols \"FUNDAMENTAL-STREAM\")",
        "(let ((package (find-package \"NCL-GRAY\")))
           (ncl-ext::lock-package package)
           (let ((found (fboundp (find-symbol \"STREAM-READ-CHAR\" package))))
             (ncl-ext::unlock-package package)
             found))",
    ] {
        let mut runtime = start();
        assert_true(&mut runtime, source);
        assert!(!runtime.object.gray_protocol_unloaded(), "{source}");
        assert_true(
            &mut runtime,
            "(streamp (make-instance 'ncl-gray:fundamental-character-io-stream))",
        );
    }
}

#[test]
fn a_stream_operation_on_another_instance_is_a_type_error_and_loads_nothing() {
    let mut runtime = start();
    runtime
        .eval("(defclass bare () ())")
        .unwrap_or_else(|error| panic!("defclass: {error}"));
    assert_true(
        &mut runtime,
        "(let ((bare (make-instance 'bare)))
           (handler-case (progn (write-char #\\a bare) nil)
             (type-error (c) (eq bare (type-error-datum c)))))",
    );
    assert!(runtime.object.gray_protocol_unloaded());
}

#[test]
fn the_reader_variables_of_the_first_user_do_not_reach_the_definitions() {
    let mut runtime = start();
    assert_true(
        &mut runtime,
        "(let ((*read-base* 2) (*read-default-float-format* 'double-float))
           (read-from-string \"ncl-gray:stream-read-byte\")
           (and (eql *read-base* 2)
                (eq *read-default-float-format* 'double-float)
                (eql (read-from-string \"10\") 2)))",
    );
    assert!(!runtime.object.gray_protocol_unloaded());
    assert_true(
        &mut runtime,
        "(equal (stream-element-type (make-instance 'ncl-gray:fundamental-binary-io-stream))
                '(unsigned-byte 8))",
    );
}

#[test]
fn the_symbols_of_the_user_package_do_not_reach_the_definitions() {
    let mut runtime = start();
    runtime
        .eval(
            "(shadow \"LENGTH\" \"COMMON-LISP-USER\")
             (defun length (sequence) 0)
             (defconstant index 0)",
        )
        .unwrap_or_else(|error| panic!("user definitions: {error}"));
    assert!(runtime.object.gray_protocol_unloaded());
    runtime
        .eval(
            "(progn (defclass sink (ncl-gray:fundamental-character-output-stream) ())
                    (defvar *written* 0)
                    (defmethod ncl-gray:stream-write-char ((stream sink) character)
                      (setq *written* (+ *written* 1))
                      character))",
        )
        .unwrap_or_else(|error| panic!("sink: {error}"));
    assert_true(
        &mut runtime,
        "(progn (write-string \"ab\" (make-instance 'sink)) (eql *written* 2))",
    );
    for source in [
        "(eq *package* (find-package \"COMMON-LISP-USER\"))",
        "(null (package-use-list \"NCL-GRAY\"))",
        "(null (find-symbol \"CAR\" \"NCL-GRAY\"))",
        "(null (find-symbol \"CHARACTERS\" \"COMMON-LISP-USER\"))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn the_definitions_survive_a_collection_and_keep_user_methods() {
    let mut runtime = start();
    runtime
        .eval(
            "(progn (defclass sink (ncl-gray:fundamental-character-output-stream) ())
                    (defvar *written* nil)
                    (defmethod ncl-gray:stream-write-char ((stream sink) character)
                      (push character *written*)
                      character))",
        )
        .unwrap_or_else(|error| panic!("sink: {error}"));
    runtime
        .context
        .collect(true)
        .unwrap_or_else(|error| panic!("collect: {error:?}"));
    assert_true(
        &mut runtime,
        "(progn (find-all-symbols \"STREAM-WRITE-CHAR\")
                (find-symbol \"STREAM-WRITE-CHAR\" \"NCL-GRAY\")
                (write-string \"ab\" (make-instance 'sink))
                (equal *written* (list #\\b #\\a)))",
    );
}

#[test]
fn the_evaluation_bypasses_and_restores_the_pass_runner_and_options() {
    let runs = Rc::new(Cell::new(0_usize));
    let counter = Rc::clone(&runs);
    let options = RuntimeOptions::default();
    let mut runtime = Runtime::with_options_and_pass_runner(options, move |passes, module| {
        counter.set(counter.get() + 1);
        passes.run(module)
    })
    .unwrap_or_else(|error| panic!("runtime: {error}"));
    let mut runs_of = |source: &str| {
        let before = runs.get();
        assert_true(&mut runtime, source);
        runs.get() - before
    };

    let unrelated = runs_of("(let ((name \"CAR\")) (find-symbol name \"COMMON-LISP\"))");
    let first_use = runs_of("(let ((name \"%STREAMP\")) (find-symbol name \"NCL-GRAY\"))");
    assert!(unrelated > 0);
    assert_eq!(first_use, unrelated);
    assert!(!runtime.object.gray_protocol_unloaded());
    assert_eq!(runtime.access.compilation.options(), options);
}

#[test]
fn a_definition_that_cannot_be_evaluated_is_reported_and_tried_again() -> Result<(), RuntimeError> {
    let runs = Rc::new(Cell::new(0_usize));
    let counter = Rc::clone(&runs);
    let options = RuntimeOptions::default();
    let mut runtime = Runtime::with_options_and_pass_runner(options, move |passes, module| {
        counter.set(counter.get() + 1);
        passes.run(module)
    })?;
    // One form, because a locked current package also rejects the reader.
    let failed = runtime.eval(
        "(progn (ncl-ext::lock-package (find-package \"COMMON-LISP-USER\"))
                (find-symbol \"STREAM-READ-CHAR\" \"NCL-GRAY\"))",
    );
    assert!(
        !matches!(failed, Ok(_) | Err(RuntimeError::Read(_))),
        "{:?}",
        failed.map(|_| ())
    );
    assert!(runtime.object.gray_protocol_unloaded());
    assert_eq!(runtime.access.compilation.options(), options);
    assert!(runtime.access.compilation.has_pass_runner());

    let before = runs.get();
    runtime
        .eval("(ncl-ext::unlock-package (cl:find-package \"COMMON-LISP-USER\"))")
        .unwrap_or_else(|error| panic!("unlock: {error}"));
    assert!(runs.get() > before);
    assert_true(&mut runtime, "(fboundp 'ncl-gray:stream-read-char)");
    assert!(!runtime.object.gray_protocol_unloaded());
    assert_true(&mut runtime, "(null (package-use-list \"NCL-GRAY\"))");
    Ok(())
}

#[test]
fn the_load_port_cannot_evaluate_without_an_active_runtime() {
    let object = ncl_object::Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ncl_object::ThreadContext::new();
    ctx.register(&object)
        .unwrap_or_else(|error| panic!("register: {error:?}"));

    assert_eq!(
        ncl_object::LoadPort::load_gray_protocol(&crate::load::RuntimeLoadPort, &mut ctx, &object),
        Err(ncl_object::ObjectError::Layout)
    );
}
