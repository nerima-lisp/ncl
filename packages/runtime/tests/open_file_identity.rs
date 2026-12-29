//! Tests the identity of the file connected to an output stream.

use ncl_runtime::Runtime;

#[test]
fn output_stream_keeps_the_open_file_after_path_replacement() {
    let directory = std::env::temp_dir().join(format!("ncl-open-identity-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("original");
    let moved = directory.join("moved");
    std::fs::write(&path, b"old").unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(defparameter *identity-test-stream* (open \"{}\" :direction :output :if-exists :overwrite))",
        path.display()
    );
    runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("open: {error}"));
    std::fs::rename(&path, &moved).unwrap_or_else(|error| panic!("rename: {error}"));
    std::fs::write(&path, b"replacement").unwrap_or_else(|error| panic!("replacement: {error}"));
    runtime
        .eval("(progn (write-char #\\X *identity-test-stream*) (close *identity-test-stream*))")
        .unwrap_or_else(|error| panic!("write: {error}"));
    let original = std::fs::read(&moved).unwrap_or_else(|error| panic!("original: {error}"));
    let replacement = std::fs::read(&path).unwrap_or_else(|error| panic!("replacement: {error}"));
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert_eq!(original, b"Xld");
    assert_eq!(replacement, b"replacement");
}

#[test]
fn io_stream_reads_and_measures_the_open_file_after_replacement() {
    let directory = std::env::temp_dir().join(format!("ncl-io-identity-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("original");
    let moved = directory.join("moved");
    std::fs::write(&path, b"old").unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(defparameter *io-identity-test-stream* (open \"{}\" :direction :io :if-exists :overwrite))",
        path.display()
    );
    runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("open: {error}"));
    std::fs::rename(&path, &moved).unwrap_or_else(|error| panic!("rename: {error}"));
    std::fs::write(&path, b"replacement").unwrap_or_else(|error| panic!("replacement: {error}"));
    let value = runtime
        .eval("(if (and (= (file-length *io-identity-test-stream*) 3) (char= (read-char *io-identity-test-stream*) #\\o) (write-char #\\X *io-identity-test-stream*) (close *io-identity-test-stream* :abort t)) 1 0)")
        .unwrap_or_else(|error| panic!("io: {error}"));
    let original = std::fs::read(&moved).unwrap_or_else(|error| panic!("original: {error}"));
    let replacement = std::fs::read(&path).unwrap_or_else(|error| panic!("replacement: {error}"));
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
    assert_eq!(original, b"oXd");
    assert_eq!(replacement, b"replacement");
}
