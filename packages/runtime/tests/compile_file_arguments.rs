//! COMPILE-FILE argument list shape.

use ncl_runtime::Runtime;
use std::fs;

#[test]
fn compile_file_accepts_keyword_arguments_and_rejects_an_unpaired_one() {
    let source = std::env::temp_dir().join(format!(
        "ncl-compile-file-arguments-{}.lisp",
        std::process::id()
    ));
    if let Err(error) = fs::write(&source, "42") {
        panic!("source creation failed: {error}");
    }
    let path = format!("{:?}", source.to_string_lossy());
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    let observed = runtime
        .eval(&format!(
            "(list (not (null (compile-file {path} :verbose nil :print nil))) \
                   (handler-case (compile-file {path} :verbose) (program-error () :odd)) \
                   (handler-case (compile-file) (program-error () :missing)))"
        ))
        .unwrap_or_else(|error| panic!("COMPILE-FILE calls failed: {error}"));
    assert_eq!(runtime.format_result(observed), "(T :ODD :MISSING)");
    if let Err(error) = fs::remove_file(&source) {
        panic!("source cleanup failed: {error}");
    }
    if let Err(error) = fs::remove_file(source.with_extension("fasl")) {
        panic!("output cleanup failed: {error}");
    }
}
