//! The terminal input regression is run by the normal integration test suite.

#[cfg(unix)]
#[test]
fn terminal_file_input_reads_available_characters() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/terminal_file_input.py");
    let output = std::process::Command::new("python3")
        .args([
            "-I",
            script.to_str().unwrap_or_default(),
            env!("CARGO_BIN_EXE_ncl"),
        ])
        .output()
        .unwrap_or_else(|error| panic!("terminal test: {error}"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
