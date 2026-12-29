//! A partial final binary element is not returned as a complete element.

use ncl_runtime::Runtime;

#[test]
fn partial_binary_element_reports_eof_without_advancing_the_position() {
    let path = std::env::temp_dir().join(format!("ncl-partial-binary-{}", std::process::id()));
    std::fs::write(&path, [1_u8, 2, 3]).unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = format!(
        "(with-open-file (s \"{}\" :direction :input :element-type '(unsigned-byte 16)) \
           (if (and (= (read-byte s) 513) (= (file-position s) 1) \
                    (eq (read-byte s nil :done) :done) (= (file-position s) 1) \
                    (eq (read-byte s nil :done) :done)) 1 0))",
        path.display()
    );
    let value = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("cleanup: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}
