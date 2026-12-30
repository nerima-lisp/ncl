//! Circular condition-system inputs, each in a child process bounded in time and
//! resident memory.

use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

const CASE_VARIABLE: &str = "NCL_CONDITION_CYCLE_CASE";
const TIME_LIMIT: Duration = Duration::from_secs(90);
const RESIDENT_LIMIT_KIB: u64 = 2 * 1024 * 1024;

const CASES: &[&str] = &[
    "(let ((x (list 'condition))) (setf (cdr x) x) \
       (ncl-ext::define-condition-class 'foo x nil nil nil))",
    "(progn (ncl-ext::define-condition-class 'foo '(foo) nil nil nil) (make-condition 'foo))",
    "(progn (define-condition foo (foo) ()) (make-condition 'foo))",
    "(progn (define-condition condition () ()) (make-condition 'condition))",
    "(let ((x (list 'condition))) (setf (cdr x) x) (ncl-ext::push-handler-group x nil))",
    "(let ((x (list #'identity))) (setf (cdr x) x) (ncl-ext::push-handler-group nil x))",
    "(restart-bind ((foo (lambda () nil))) \
       (let ((x (list (find-restart 'foo)))) (setf (cdr x) x) \
         (with-condition-restarts (make-condition 'simple-condition) x nil)))",
    "(restart-bind ((foo (lambda (&rest x) x) \
                      :interactive-function \
                      (lambda () (let ((x (list 1))) (setf (cdr x) x) x)))) \
       (invoke-restart-interactively 'foo))",
    "(let ((a (ncl-ext::push-handler 'error #'identity)) \
           (b (ncl-ext::push-handler 'error #'identity))) \
       (setf (svref b 3) b) (signal (make-condition 'simple-condition)))",
    "(let ((v (vector 0 'x #'identity nil 1))) (setf (svref v 3) v) \
       (ncl-ext::pop-handler v) (signal (make-condition 'simple-condition)))",
    "(let ((v (vector 0 'x #'identity nil 1))) (ncl-ext::pop-handler v) \
       (restart-bind ((foo (lambda () nil))) \
         (setf (svref v 3) (find-restart 'foo)) (compute-restarts)))",
    "(handler-bind ((error #'identity)) \
       (restart-bind ((foo (lambda () nil))) \
         (ncl-ext::condition-slot-ref (find-restart 'foo) 5)))",
    "(progn \
       (define-condition holder () \
         ((a :initarg :a) (b :initarg :b) (c :initarg :c) (d :initarg :d) \
          (e :initarg :e) (f :initarg :f) (g :initarg :g))) \
       (let ((v (vector 0 'x #'identity nil 1))) (setf (svref v 3) v) \
         (ncl-ext::pop-restart (make-condition 'holder :f v :g 1)) \
         (signal (make-condition 'simple-condition))))",
];

/// The resident set of `pid`, or `None` once the process has no memory to report.
fn resident_kib(pid: u32) -> std::io::Result<Option<u64>> {
    if cfg!(target_os = "linux") {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
        return Ok(status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok()));
    }
    let output = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().parse().ok())
}

fn bounded(child: &mut Child) -> std::io::Result<Result<(), String>> {
    let deadline = Instant::now() + TIME_LIMIT;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status
                .success()
                .then_some(())
                .ok_or_else(|| status.to_string()));
        }
        let resident = resident_kib(child.id())?.unwrap_or(0);
        let exceeded = if resident > RESIDENT_LIMIT_KIB {
            Some(format!("resident memory reached {resident} KiB"))
        } else if Instant::now() >= deadline {
            Some("timed out".to_owned())
        } else {
            None
        };
        if let Some(exceeded) = exceeded {
            child.kill()?;
            child.wait()?;
            return Ok(Err(exceeded));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn circular_condition_inputs_signal_errors() -> Result<(), Box<dyn std::error::Error>> {
    let mut failures = Vec::new();
    for (index, source) in CASES.iter().enumerate() {
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--exact", "circular_condition_inputs_child", "--ignored"])
            .env(CASE_VARIABLE, index.to_string())
            .spawn()?;
        if let Err(reason) = bounded(&mut child)? {
            failures.push(format!("{source}: {reason}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
#[ignore = "run only through the bounded parent test"]
fn circular_condition_inputs_child() -> Result<(), Box<dyn std::error::Error>> {
    let source = CASES
        .get(std::env::var(CASE_VARIABLE)?.parse::<usize>()?)
        .ok_or("unknown case")?;
    let mut runtime = ncl_runtime::Runtime::new()?;
    let form = format!("(handler-case {source} (error () :caught))");
    let value = runtime.eval(&form)?;
    assert_eq!(runtime.format_result(value), ":CAUGHT", "{source}");
    Ok(())
}
