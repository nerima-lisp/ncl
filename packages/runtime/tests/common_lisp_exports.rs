use ncl_runtime::Runtime;

#[test]
fn private_common_lisp_symbols_remain_usable_without_being_inherited() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(eq *package* (find-package \"COMMON-LISP-USER\"))",
        "(eq (nth-value 1 (find-symbol \"%CLOS-DISPATCH\" \"COMMON-LISP\")) :internal)",
        "(not (eq '%clos-dispatch 'cl::%clos-dispatch))",
        "(eq (intern \"%CLOS-DISPATCH\" \"COMMON-LISP\") 'cl::%clos-dispatch)",
        "(string= (write-to-string 'cl::%clos-dispatch) \"COMMON-LISP::%CLOS-DISPATCH\")",
        "(progn (defstruct exports-test-structure value) (= (exports-test-structure-value (make-exports-test-structure :value 42)) 42))",
        "(progn (defgeneric exports-test-generic (x)) (defmethod exports-test-generic ((x integer)) x) (= (exports-test-generic 42) 42))",
        "(= (let ((count 0)) (do-external-symbols (s \"COMMON-LISP\" count) (incf count))) 978)",
    ] {
        let result = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(result), "T", "{source}");
    }
}
