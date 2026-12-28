//! FASL container restoration and malformed graph loading across processes.

use ncl_objfile::{Architecture, FaslReader, FaslWriter};
use ncl_runtime::{Runtime, RuntimeError};
use std::error::Error;
use std::path::Path;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

fn child(path: &Path, check: &str, expected: &str) -> TestResult {
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", "child_entry", "--nocapture"])
        .env("NCL_BEHAVIOR_FASL", path)
        .env("NCL_BEHAVIOR_CHECK", check)
        .env("NCL_BEHAVIOR_EXPECTED", expected)
        .output()?;
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn child_entry() -> TestResult {
    let Some(path) = std::env::var_os("NCL_BEHAVIOR_FASL") else {
        return Ok(());
    };
    let check = std::env::var("NCL_BEHAVIOR_CHECK")?;
    let mut runtime = Runtime::new()?;
    let loaded = runtime.load_file(path);
    if check == "invalid" {
        assert!(loaded.is_err(), "corrupt graph loaded successfully");
    } else if check == "truncated-header" {
        let expected = std::env::var("NCL_BEHAVIOR_EXPECTED")?;
        assert!(
            matches!(&loaded, Err(RuntimeError::Native(message)) if message == &expected),
            "{loaded:?}"
        );
    } else {
        loaded?;
        let result = runtime.eval(&check)?;
        assert_eq!(
            runtime.format_result(result),
            std::env::var("NCL_BEHAVIOR_EXPECTED")?,
            "{check}"
        );
    }
    Ok(())
}

fn table_survives_another_process(test: &str, weakness: &str) -> TestResult {
    let directory = std::env::temp_dir().join(format!(
        "ncl-behavior-{}-{test}-{weakness}",
        std::process::id()
    ));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    let mut runtime = Runtime::new()?;
    let input = format!(
        "(defparameter *fasl-behavior* '#.(let ((table (make-hash-table :test '{test} :weakness {weakness})) (key (vector 13)) (value (vector 42))) (setf (gethash key table) value (gethash 17 table) 99) (vector table key value table)))"
    );
    std::fs::write(&source, input)?;
    let (fasl, _) = runtime.compile_file(&source)?;
    let check = format!(
        "(let ((table (aref *fasl-behavior* 0)) (key (aref *fasl-behavior* 1)) (value (aref *fasl-behavior* 2))) (list (eq table (aref *fasl-behavior* 3)) (eq (hash-table-test table) '{test}) (eq (ncl-gc::hash-table-weakness table) {weakness}) (eq (gethash key table) value) (= (gethash 17 table) 99) {} (= (aref value 0) 42)))",
        if test == "equalp" {
            "(eq (gethash (vector 13) table) value)"
        } else {
            "t"
        }
    );
    child(&fasl, &check, "(T T T T T T T)")?;
    std::fs::remove_file(fasl)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}

macro_rules! table_test {
    ($name:ident, $test:literal, $weakness:literal) => {
        #[test]
        fn $name() -> TestResult {
            table_survives_another_process($test, $weakness)
        }
    };
}

table_test!(table_eq, "eq", "nil");
table_test!(table_eql, "eql", "nil");
table_test!(table_equalp, "equalp", "nil");
table_test!(table_weak_key, "eq", ":key");
table_test!(table_weak_value, "eq", ":value");
table_test!(table_weak_key_and_value, "eq", ":key-and-value");
table_test!(table_weak_key_or_value, "eq", ":key-or-value");

#[test]
fn equalp_table_lookup_before_compilation() -> TestResult {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval("(let ((table (make-hash-table :test 'equalp))) (setf (gethash (vector 13) table) 42) (eql (gethash (vector 13) table) 42))")?;
    assert_eq!(runtime.format_result(result), "T");
    Ok(())
}

#[test]
fn arrays_survive_another_process() -> TestResult {
    let directory = std::env::temp_dir().join(format!("ncl-arrays-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    let mut runtime = Runtime::new()?;
    std::fs::write(
        &source,
        r"(defparameter *fasl-behavior* '#.(let* ((base (make-array '(2 2) :initial-contents '((1 2) (3 4)))) (view (make-array 2 :displaced-to base :displaced-index-offset 1)) (cycle (make-array 1))) (setf (aref base 0 0) base (aref cycle 0) cycle) (vector view base cycle)))",
    )?;
    let (fasl, _) = runtime.compile_file(&source)?;
    child(
        &fasl,
        "(let* ((view (aref *fasl-behavior* 0)) (base (aref *fasl-behavior* 1)) (cycle (aref *fasl-behavior* 2))) (and (equal (array-dimensions base) '(2 2)) (equal (array-dimensions view) '(2)) (eq (array-displacement view) base) (= (aref view 0) 2) (= (aref view 1) 3) (eq (aref base 0 0) base) (eq (aref cycle 0) cycle)))",
        "T",
    )?;
    std::fs::remove_file(fasl)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}

#[test]
fn malformed_graphs_fail_through_file_loading() -> TestResult {
    let directory = std::env::temp_dir().join(format!("ncl-corrupt-graph-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    std::fs::write(&source, "42")?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime.compile_file(&source)?;
    let arch = if cfg!(target_arch = "x86_64") {
        Architecture::X86_64
    } else {
        Architecture::Aarch64
    };
    let mut image = FaslReader::read(&std::fs::read(&fasl)?, arch, 0)?;
    let mut graph = Vec::new();
    graph.extend_from_slice(&1_u32.to_le_bytes());
    graph.extend_from_slice(&1_u32.to_le_bytes());
    graph.extend_from_slice(&0_u32.to_le_bytes());
    graph.push(7);
    graph.extend_from_slice(&1_u32.to_le_bytes());
    graph.extend_from_slice(&0_u32.to_le_bytes());
    let mut tag = graph.clone();
    tag[12] = 255;
    let mut length = graph.clone();
    length[13..17].copy_from_slice(&100_u32.to_le_bytes());
    let mut reference = graph.clone();
    reference[17..21].copy_from_slice(&1_u32.to_le_bytes());
    for (bytes, check) in [
        (graph.as_slice(), "t"),
        (&graph[..graph.len() - 1], "invalid"),
        (tag.as_slice(), "invalid"),
        (length.as_slice(), "invalid"),
        (reference.as_slice(), "invalid"),
    ] {
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
        let mut payload = b"NCLRTFASL".to_vec();
        payload.extend_from_slice(&2_u16.to_le_bytes());
        payload.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        payload.extend_from_slice(&hash.to_le_bytes());
        payload.extend_from_slice(bytes);
        image.sections.debug = payload;
        std::fs::write(&fasl, FaslWriter::write(&image)?)?;
        child(&fasl, check, "T")?;
    }
    std::fs::remove_file(fasl)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}

#[test]
fn truncated_fasl_files_fail_in_another_process() -> TestResult {
    let directory = std::env::temp_dir().join(format!("ncl-truncated-fasl-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    std::fs::write(&source, "42")?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime.compile_file(&source)?;
    let bytes = std::fs::read(&fasl)?;
    child(&fasl, "t", "T")?;
    for end in [0, 1, 8, 63, bytes.len() / 2, bytes.len() - 1] {
        std::fs::write(&fasl, &bytes[..end])?;
        let expected = if end < 8 {
            "invalid FASL magic".to_owned()
        } else if end < 64 {
            format!("object file error: truncated input at {end}, need 64 bytes")
        } else if end < 91 {
            "invalid runtime FASL payload magic".to_owned()
        } else {
            "invalid runtime FASL payload length".to_owned()
        };
        child(&fasl, "truncated-header", &expected)?;
    }
    std::fs::remove_file(fasl)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}
