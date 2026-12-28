//! Loading a damaged FASL returns a value or an error and never ends the process.

use ncl_objfile::{Architecture, FaslReader, FaslWriter};
use ncl_runtime::Runtime;
use std::error::Error;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

/// Magic, version, payload length, and hash precede the object graph.
const GRAPH_START: usize = 27;

const SOURCE: &str = r#"(defparameter *fasl-corruption*
  '#.(let ((table (make-hash-table :test 'equal)))
       (setf (gethash "key" table) 2/3)
       (vector table #C(2 3) 1.5d0 100000000000000000000 #\a 'car (cons 1 "two")
               (make-array 3 :element-type 'bit :initial-element 1))))"#;

const fn rewrites(byte: u8) -> [u8; 6] {
    [0, 1, 255, byte ^ 1, byte ^ 4, byte ^ 0x80]
}

fn graph_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn child_entry() -> TestResult {
    let Some(directory) = std::env::var_os("NCL_CORRUPTION_DIRECTORY") else {
        return Ok(());
    };
    let directory = std::path::PathBuf::from(directory);
    let original = std::fs::read(directory.join("source.fasl"))?;
    let damaged = directory.join("damaged.fasl");
    let architecture = if cfg!(target_arch = "x86_64") {
        Architecture::X86_64
    } else {
        Architecture::Aarch64
    };
    let mut runtime = Runtime::new()?;

    for end in 0..original.len() {
        std::fs::write(&damaged, &original[..end])?;
        assert!(runtime.load_file(&damaged).is_err(), "truncation at {end}");
    }
    for offset in 0..original.len() {
        for value in rewrites(original[offset]) {
            let mut bytes = original.clone();
            bytes[offset] = value;
            std::fs::write(&damaged, bytes)?;
            eprintln!("file byte {offset} = {value}");
            let _ = runtime.load_file(&damaged);
        }
    }

    let mut image = FaslReader::read(&original, architecture, 0)?;
    let payload = image.sections.debug.clone();
    // The payload is rehashed so that the truncation reaches the graph decoder.
    for end in GRAPH_START..payload.len() {
        let mut bytes = payload[..end].to_vec();
        let length = u64::try_from(end - GRAPH_START)?;
        bytes[GRAPH_START - 16..GRAPH_START - 8].copy_from_slice(&length.to_le_bytes());
        let hash = graph_hash(&bytes[GRAPH_START..]);
        bytes[GRAPH_START - 8..GRAPH_START].copy_from_slice(&hash.to_le_bytes());
        image.sections.debug = bytes;
        std::fs::write(&damaged, FaslWriter::write(&image)?)?;
        assert!(
            runtime.load_file(&damaged).is_err(),
            "graph truncation at {end}"
        );
    }
    Ok(())
}

#[test]
fn every_damaged_fasl_load_returns() -> TestResult {
    let directory = std::env::temp_dir().join(format!("ncl-fasl-damage-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    std::fs::write(&source, SOURCE)?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime.compile_file(&source)?;
    runtime.load_file(&fasl)?;
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", "child_entry", "--nocapture"])
        .env("NCL_CORRUPTION_DIRECTORY", &directory)
        .output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let tail: Vec<_> = log.lines().rev().take(30).collect();
    assert!(output.status.success(), "{}: {tail:#?}", output.status);
    std::fs::remove_dir_all(directory)?;
    Ok(())
}
