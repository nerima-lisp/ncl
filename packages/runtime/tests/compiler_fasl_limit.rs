//! FASL output from a source near the file size limit can be loaded.

use std::io::Write;

use ncl_runtime::Runtime;

#[test]
fn compile_file_output_remains_loadable_near_source_size_limit() {
    let path = std::env::temp_dir().join(format!("ncl-fasl-limit-{}.lisp", std::process::id()));
    let fasl = path.with_extension("fasl");
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(&path).unwrap_or_else(|error| panic!("source: {error}")),
    );
    file.write_all(b"; ")
        .unwrap_or_else(|error| panic!("source prefix: {error}"));
    let padding = [b' '; 4096];
    let remaining = 256 * 1024 * 1024 - 90 - 2;
    for _ in 0..remaining / padding.len() {
        file.write_all(&padding)
            .unwrap_or_else(|error| panic!("source padding: {error}"));
    }
    file.write_all(&padding[..remaining % padding.len()])
        .unwrap_or_else(|error| panic!("source tail: {error}"));
    file.flush()
        .unwrap_or_else(|error| panic!("source flush: {error}"));
    drop(file);
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let compiled = runtime.eval(&format!("(compile-file \"{}\")", path.display()));
    let fasl_size = std::fs::metadata(&fasl).map(|metadata| metadata.len());
    let result = runtime.eval(&format!("(load \"{}\")", fasl.display()));
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("source cleanup: {error}"));
    if fasl.exists() {
        std::fs::remove_file(&fasl).unwrap_or_else(|error| panic!("FASL cleanup: {error}"));
    }
    compiled.unwrap_or_else(|error| panic!("compile-file: {error}"));
    let size = fasl_size.unwrap_or_else(|error| panic!("FASL metadata: {error}"));
    assert!(size > 0);
    assert!(size <= 256 * 1024 * 1024 + 64 + 9 + 2 + 8 + 8);
    let result = result.unwrap_or_else(|error| panic!("load: {error}"));
    assert_eq!(runtime.format_result(result), "T");
}
