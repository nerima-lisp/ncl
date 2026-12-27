//! Common Lisp package export and symbol identity contracts.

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

#[test]
fn fasl_load_preserves_private_symbol_references() {
    let path = std::env::temp_dir().join(format!(
        "ncl-private-symbol-fasl-{}.lisp",
        std::process::id()
    ));
    std::fs::write(
        &path,
        "(progn (defstruct fasl-private-test value) (eq 'cl::%structure-ref (find-symbol \"%STRUCTURE-REF\" \"COMMON-LISP\")))",
    )
    .unwrap_or_else(|error| panic!("source: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .compile_file(&path)
        .unwrap_or_else(|error| panic!("compile: {error}"));
    let result = runtime
        .load_file(path.with_extension("fasl"))
        .unwrap_or_else(|error| panic!("load: {error}"));
    assert_eq!(runtime.format_result(result), "T");
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("source cleanup: {error}"));
    std::fs::remove_file(path.with_extension("fasl"))
        .unwrap_or_else(|error| panic!("FASL cleanup: {error}"));
}
