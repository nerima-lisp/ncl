//! The command line and the environment as Lisp code reads them.

use std::process::{Command, Output};

fn eval(source: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", source])
        .env("NCL_TEST_PRESENT", "value with spaces")
        .env("NCL_TEST_EMPTY", "")
        .env_remove("NCL_TEST_ABSENT")
        .output()
        .unwrap_or_else(|error| panic!("run ncl: {error}"))
}

fn printed(source: &str) -> String {
    let output = eval(source);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

#[test]
fn posix_getenv_returns_the_value_or_nil() {
    assert_eq!(
        printed(
            "(list (ncl-ffi::posix-getenv \"NCL_TEST_PRESENT\") \
                   (ncl-ffi::posix-getenv \"NCL_TEST_EMPTY\") \
                   (ncl-ffi::posix-getenv \"NCL_TEST_ABSENT\") \
                   (ncl-ffi::posix-getenv \"NCL_TEST_PRESENT=value\"))"
        ),
        "(\"value with spaces\" \"\" NIL NIL)"
    );
}

#[test]
fn posix_getenv_reads_a_name_that_is_not_a_simple_string() {
    assert_eq!(
        printed(
            "(ncl-ffi::posix-getenv \
               (make-array 18 :element-type (quote character) \
                              :initial-contents \"NCL_TEST_PRESENTXX\" :fill-pointer 16))"
        ),
        "\"value with spaces\""
    );
}

#[test]
fn posix_getenv_rejects_a_name_that_is_not_a_string() {
    assert_eq!(
        printed(
            "(list (handler-case (ncl-ffi::posix-getenv 1) (type-error () :type-error)) \
                   (handler-case (ncl-ffi::posix-getenv (vector)) (type-error () :type-error)))"
        ),
        "(:TYPE-ERROR :TYPE-ERROR)"
    );
}

#[test]
fn posix_argv_holds_the_command_line_with_the_program_name_first() {
    let source =
        "(list (stringp (car ncl-image::*posix-argv*)) (car (cdr ncl-image::*posix-argv*)))";
    assert_eq!(printed(source), "(T \"--eval\")");
}
