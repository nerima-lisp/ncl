//! Quoted lists longer than the compiler's stack could once hold.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The entry counts of the largest tables in babel and flexi-streams.
const INTEGERS: usize = 21_941;
const PAIRS: usize = 24_300;

struct SourceFile {
    path: PathBuf,
}

impl SourceFile {
    fn new(name: &str, source: &str) -> std::io::Result<Self> {
        let path =
            std::env::temp_dir().join(format!("ncl-long-list-{name}-{}.lisp", std::process::id()));
        std::fs::write(&path, source)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        for path in [self.path.clone(), self.path.with_extension("fasl")] {
            if path.exists()
                && let Err(error) = std::fs::remove_file(&path)
            {
                eprintln!("{}: {error}", path.display());
            }
        }
    }
}

fn integers(count: usize) -> Result<String, std::fmt::Error> {
    let mut text = String::new();
    for value in 0..count {
        write!(text, "{value} ")?;
    }
    Ok(text)
}

fn pairs(count: usize) -> Result<String, std::fmt::Error> {
    let mut text = String::new();
    for value in 0..count {
        write!(text, "({value} {}) ", value + 1)?;
    }
    Ok(text)
}

/// A form whose value is `list` copied into a local macro's expander.
///
/// `load` keeps the object of a plain `quote` form instead of converting it.
fn converted(list: &str) -> String {
    format!("(macrolet ((l () (list 'quote '{list}))) (l))")
}

fn check(runtime: &mut Runtime, forms: &[(&str, &str)]) -> TestResult {
    for (source, expected) in forms {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

#[test]
fn load_accepts_a_long_list_of_integers() -> TestResult {
    let file = SourceFile::new(
        "integers",
        &format!(
            "(defparameter *quoted* '({0})) (defparameter *long* {1})",
            integers(INTEGERS)?,
            converted(&format!("({})", integers(INTEGERS)?))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[
            ("(list (length *quoted*) (length *long*))", "(21941 21941)"),
            ("(every #'eql *quoted* *long*)", "T"),
            ("(list (first *long*) (nth 12000 *long*))", "(0 12000)"),
            ("(last *long*)", "(21940)"),
            (
                "(let ((n -1)) (every (lambda (x) (= x (incf n))) *long*))",
                "T",
            ),
        ],
    )
}

#[test]
fn load_accepts_a_long_list_of_pairs() -> TestResult {
    let file = SourceFile::new(
        "pairs",
        &format!(
            "(defparameter *pairs* {})",
            converted(&format!("({})", pairs(PAIRS)?))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[
            ("(length *pairs*)", "24300"),
            ("(nth 12000 *pairs*)", "(12000 12001)"),
            ("(last *pairs*)", "((24299 24300))"),
        ],
    )
}

#[test]
fn compile_file_and_fasl_load_accept_a_long_list_in_a_function() -> TestResult {
    let file = SourceFile::new(
        "function",
        &format!(
            "(defun long-list () {})",
            converted(&format!("({})", integers(INTEGERS)?))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.compile_file(file.path())?;
    runtime.load_file(file.path().with_extension("fasl"))?;
    check(
        &mut runtime,
        &[
            ("(length (long-list))", "21941"),
            ("(last (long-list))", "(21940)"),
            ("(eq (long-list) (long-list))", "T"),
        ],
    )
}

#[test]
fn load_accepts_a_long_list_in_a_macrolet_expander() -> TestResult {
    let file = SourceFile::new(
        "macrolet",
        &format!(
            "(defparameter *expanded* (macrolet ((m () (list 'quote '({})))) (m)))",
            integers(INTEGERS)?
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[
            ("(length *expanded*)", "21941"),
            ("(last *expanded*)", "(21940)"),
        ],
    )
}

#[test]
fn compile_file_and_fasl_load_accept_a_long_list_in_a_macrolet_expander() -> TestResult {
    let file = SourceFile::new(
        "macrolet-function",
        &format!(
            "(defun expanded-list () (macrolet ((m () (list 'quote '({})))) (m)))",
            integers(INTEGERS)?
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.compile_file(file.path())?;
    runtime.load_file(file.path().with_extension("fasl"))?;
    check(
        &mut runtime,
        &[
            ("(length (expanded-list))", "21941"),
            ("(last (expanded-list))", "(21940)"),
        ],
    )
}

#[test]
fn load_accepts_a_long_list_in_a_symbol_macro() -> TestResult {
    let file = SourceFile::new(
        "symbol-macro",
        &format!(
            "(defparameter *named* (symbol-macrolet ((l '({}))) (list (length l) (last l))))",
            integers(INTEGERS)?
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(&mut runtime, &[("*named*", "(21941 (21940))")])
}

#[test]
fn a_long_dotted_list_keeps_its_last_cdr() -> TestResult {
    let file = SourceFile::new(
        "dotted",
        &format!(
            "(defparameter *dotted* {})",
            converted(&format!("({} . end)", integers(12_000)?))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[
            ("(last *dotted*)", "(11999 . END)"),
            ("(cdr (nthcdr 11999 *dotted*))", "END"),
        ],
    )
}

#[test]
fn a_long_list_keeps_the_identity_of_a_shared_string() -> TestResult {
    let file = SourceFile::new(
        "shared",
        &format!(
            "(defparameter *shared* {})",
            converted(&format!("(#1=\"text\" {} #1#)", integers(12_000)?))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[(
            "(list (eq (first *shared*) (car (last *shared*))) (first *shared*))",
            "(T \"text\")",
        )],
    )
}

#[test]
fn a_list_nested_in_its_first_elements_survives_a_collection() -> TestResult {
    const DEPTH: usize = 100;
    let file = SourceFile::new(
        "nested",
        &format!(
            "(defparameter *nested* {})",
            converted(&format!(
                "{}leaf{}",
                "(".repeat(DEPTH),
                " tail)".repeat(DEPTH)
            ))
        ),
    )?;
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    runtime.load_file(file.path())?;
    check(
        &mut runtime,
        &[(
            "(let ((x *nested*) (depth 0))
               (loop while (consp x)
                     do (unless (equal (cdr x) '(tail)) (return :wrong-tail))
                        (setq x (car x))
                        (incf depth)
                     finally (return (list x depth))))",
            "(LEAF 100)",
        )],
    )
}
