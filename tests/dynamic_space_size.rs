//! End-to-end tests for the heap size option and for arguments that are not UTF-8.

#[path = "common/mod.rs"]
mod common;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

const BINARIES: [&str; 2] = [
    env!("CARGO_BIN_EXE_ncl"),
    env!("CARGO_BIN_EXE_ncl-profiler"),
];

fn run<A: AsRef<OsStr>>(binary: &str, arguments: &[A]) -> Output {
    common::run_command(Command::new(binary).args(arguments))
}

/// Allocate a vector of `length` words, whose contents alone take `length * 8` bytes.
fn vector_length(options: &[&str], length: usize) -> String {
    let form =
        format!("(handler-case (length (make-array {length})) (storage-condition () :exhausted))");
    let mut arguments = options.to_vec();
    arguments.extend(["--eval", &form]);
    let result = run(env!("CARGO_BIN_EXE_ncl"), &arguments);
    assert!(result.status.success(), "{result:?}");
    String::from_utf8_lossy(&result.stdout).trim().to_owned()
}

#[test]
fn a_larger_heap_holds_what_the_default_heap_cannot() {
    let default_heap_words = 64 * 1024 * 1024 / 8;
    assert_eq!(vector_length(&[], default_heap_words), ":EXHAUSTED");
    assert_eq!(
        vector_length(&["--dynamic-space-size=256MiB"], default_heap_words),
        default_heap_words.to_string()
    );
}

#[test]
fn exhausting_a_reduced_heap_signals_a_condition_that_can_be_caught() {
    let reduced_heap_words = 32 * 1024 * 1024 / 8;
    assert_eq!(
        vector_length(&[], reduced_heap_words),
        reduced_heap_words.to_string()
    );
    assert_eq!(
        vector_length(&["--dynamic-space-size=32MiB"], reduced_heap_words),
        ":EXHAUSTED"
    );
}

#[test]
fn invalid_heap_sizes_are_usage_errors() {
    for binary in BINARIES {
        for size in ["", "0", "-1", "64MB", "33KiB", "99999999999999999999GiB"] {
            let option = format!("--dynamic-space-size={size}");
            let result = run(binary, &[option.as_str(), "--eval", "42"]);
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(result.stdout.is_empty(), "{result:?}");
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(stderr.contains("invalid dynamic space size"), "{stderr}");
        }
    }
}

#[test]
fn a_heap_too_small_to_start_reports_an_error() {
    for binary in BINARIES {
        let result = run(binary, &["--dynamic-space-size=64KiB", "--eval", "42"]);
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty(), "{result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("CapacityExceeded"), "{stderr}");
    }
}

#[test]
fn arguments_that_are_not_utf_8_are_reported() {
    let invalid = OsStr::from_bytes(b"\xff");
    let missing_file = OsStr::from_bytes(b"/ncl-missing-directory/\xff.lisp");
    for binary in BINARIES {
        for (arguments, status) in [
            (vec![invalid], 2),
            (vec![OsStr::new("--optimization=off"), invalid], 2),
            (vec![OsStr::from_bytes(b"--dynamic-space-size=\xff")], 2),
            (vec![OsStr::new("--eval"), invalid], 2),
            (vec![OsStr::new("--eval"), OsStr::new("42"), invalid], 2),
            (vec![OsStr::new("--load"), missing_file], 1),
            (vec![OsStr::new("--script"), missing_file], 1),
            (vec![OsStr::new("--compile-file"), missing_file], 1),
        ] {
            let result = run(binary, &arguments);
            assert_eq!(
                result.status.code(),
                Some(status),
                "{arguments:?}: {result:?}"
            );
            assert!(result.stdout.is_empty(), "{arguments:?}: {result:?}");
            assert!(!result.stderr.is_empty(), "{arguments:?}: {result:?}");
        }
    }
}
