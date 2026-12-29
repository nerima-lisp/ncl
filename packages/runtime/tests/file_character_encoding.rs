//! Tests character file output and input using the same external format.

use ncl_runtime::Runtime;

#[test]
fn character_written_to_a_file_can_be_read_back() {
    let directory = std::env::temp_dir().join(format!("ncl-file-character-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let path = directory.join("characters");
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(progn (with-open-file (out \"{0}\" :direction :output) \
           (write-char #\\é out) (write-char #\\😀 out)) \
         (with-open-file (in \"{0}\") \
           (if (and (eql (peek-char nil in) #\\é) (eql (read-char in) #\\é) \
                    (progn (unread-char #\\é in) (eql (read-char in) #\\é)) \
                    (eql (read-char in) #\\😀)) 1 0)))",
        path.display()
    );
    let result = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("round trip: {error}"));
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert_eq!(result.as_fixnum(), Some(1));
}
