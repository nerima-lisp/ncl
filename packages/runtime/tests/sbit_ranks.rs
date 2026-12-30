//! `sbit` on simple bit arrays of every rank.

use ncl_runtime::Runtime;

#[test]
fn sbit_reads_and_writes_every_rank() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            r"(sbit (make-array '(2 2) :element-type 'bit :initial-element 1) 1 1)",
            "1",
        ),
        (
            r"(sbit (make-array nil :element-type 'bit :initial-element 1))",
            "1",
        ),
        (
            r"(let ((a (make-array '(2 2) :element-type 'bit :initial-element 0))) (setf (sbit a 1 0) 1) (list (sbit a 1 0) (sbit a 0 1)))",
            "(1 0)",
        ),
        (
            r"(let ((a (make-array nil :element-type 'bit :initial-element 0))) (setf (sbit a) 1) (sbit a))",
            "1",
        ),
        (
            r"(let ((a (make-array 2 :element-type 'bit :initial-element 0))) (funcall #'(setf sbit) 1 a 1) (sbit a 1))",
            "1",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    for source in [
        "(sbit (make-array 2 :element-type 'bit :adjustable t) 0)",
        "(setf (sbit (make-array 2 :element-type 'bit :fill-pointer 0) 0) 1)",
        "(sbit (make-array '(2 2) :element-type 'bit) 1)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn excess_subscripts_never_store_a_bit() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = "(let ((a (make-array 1 :element-type 'bit :initial-element 0))) (list (handler-case (sbit a 0 1) (error () :caught)) (sbit a 0)))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(value), "(:CAUGHT 0)");
}
