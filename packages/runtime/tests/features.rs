//! `*features*` is bound at startup and `#+`/`#-` read it.

use ncl_runtime::Runtime;

fn eval(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    runtime.format_result(value)
}

#[test]
fn features_names_the_implementation_and_host() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(if (member :ncl *features*) 1 0)",
        "(if (member :common-lisp *features*) 1 0)",
        "#+(and ncl common-lisp ansi-cl) 1 #-(and ncl common-lisp ansi-cl) 0",
        "#+(or darwin linux) 1 #-(or darwin linux) 0",
        "#+(or x86-64 arm64) 1 #-(or x86-64 arm64) 0",
        "#+sbcl 0 #-sbcl 1",
        "(if (and (member :64-bit *features*) (member :little-endian *features*)) 1 0)",
        "#+(and 64-bit little-endian (not 32-bit) (not big-endian)) 1 #-(and 64-bit little-endian (not 32-bit) (not big-endian)) 0",
    ] {
        assert_eq!(eval(&mut runtime, source), "1", "{source}");
    }
}

#[test]
fn reader_conditionals_follow_changes_to_the_variable() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    eval(&mut runtime, "(pushnew :added-at-run-time *features*)");
    assert_eq!(
        eval(&mut runtime, "#+added-at-run-time 1 #-added-at-run-time 0"),
        "1"
    );
    assert_eq!(
        eval(&mut runtime, "(let ((*features* nil)) (length *features*))"),
        "0"
    );
    eval(
        &mut runtime,
        "(setq *features* (remove :added-at-run-time *features*))",
    );
    assert_eq!(
        eval(&mut runtime, "#+added-at-run-time 1 #-added-at-run-time 0"),
        "0"
    );
}

#[test]
fn reader_conditionals_read_the_dynamic_binding() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(
        eval(
            &mut runtime,
            "(let ((*features* '(:zz))) (values (read-from-string \"#+zz 1 #-zz 0\")))"
        ),
        "1"
    );
    for source in [
        "(let ((*features* 5)) (read-from-string \"#+a 1\"))",
        "(let ((*features* '(:a . 5))) (read-from-string \"#+a 1\"))",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}
