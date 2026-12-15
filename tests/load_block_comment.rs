//! `LOAD` of a file whose lists end in a block comment, whitespace and `)`.

use std::path::Path;
use std::process::Command;

#[test]
fn load_reads_a_list_that_ends_with_a_block_comment_and_whitespace() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/block_comment_before_paren.lisp");
    let output = Command::new(env!("CARGO_BIN_EXE_ncl"))
        .arg("--load")
        .arg(&fixture)
        .output()
        .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "((CAR :EXTERNAL) (CAR :INHERITED) (CAR))"
    );
}
