//! `COMPILE-FILE` and `LOAD` of a literal pathname that refers to itself end
//! with a value or an error.

use ncl_runtime::Runtime;
use std::error::Error;
use std::sync::mpsc;
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(120);

/// Whether the file compiles, and, when it does, whether its output loads.
fn compile_and_load(name: &str, mutation: &str) -> Result<(bool, bool), Box<dyn Error>> {
    let directory =
        std::env::temp_dir().join(format!("ncl-pathname-cycle-{}-{name}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("literal.lisp");
    std::fs::write(
        &source,
        "(defparameter cl-user::*loaded* '#.cl-user::*path*)",
    )?;
    let mut runtime = Runtime::new()?;
    runtime.eval(&format!(
        "(progn (defparameter cl-user::*path* (pathname \"a/b\")) {mutation})"
    ))?;
    let compiled = runtime.compile_file(&source);
    eprintln!("{name}: compile-file: {compiled:?}");
    let outcome = match compiled {
        Ok((output, _)) => {
            let loaded = Runtime::new()?.load_file(output);
            eprintln!("{name}: load: {loaded:?}");
            (true, loaded.is_ok())
        }
        Err(_) => (false, false),
    };
    std::fs::remove_dir_all(&directory)?;
    Ok(outcome)
}

#[test]
fn a_self_referential_pathname_literal_compiles_and_loads_or_signals() {
    let (done, finished) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        for (name, mutation, expected) in [
            (
                "version-self",
                "(setf (slot-value cl-user::*path* 'common-lisp::version) cl-user::*path*)",
                (true, false),
            ),
            (
                "version-list",
                "(setf (slot-value cl-user::*path* 'common-lisp::version) (list cl-user::*path*))",
                (true, false),
            ),
            (
                "namestring-self",
                "(setf (slot-value cl-user::*path* 'common-lisp::namestring) cl-user::*path*)",
                (false, false),
            ),
        ] {
            let outcome = compile_and_load(name, mutation).map_err(|failure| failure.to_string());
            assert_eq!(outcome, Ok(expected), "{name}");
        }
        // The receiver is gone only after the deadline has failed the test.
        let _ = done.send(());
    });
    assert_ne!(
        finished.recv_timeout(DEADLINE),
        Err(mpsc::RecvTimeoutError::Timeout),
        "not finished within {DEADLINE:?}"
    );
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}
