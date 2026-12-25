//! Package literal evaluation tests.

use ncl_runtime::Runtime;

#[test]
fn macro_expansion_can_quote_a_package() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defmacro quoted-package () (list 'quote (find-package \"COMMON-LISP\")))")?;
    let value = runtime.eval("(eq (quoted-package) (find-package \"COMMON-LISP\"))")?;
    assert_eq!(runtime.format_result(value), "T");
    Ok(())
}

#[test]
fn macrolet_materializes_packages_in_expander_bodies() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defmacro qp () (list 'quote (find-package \"COMMON-LISP\")))")?;
    for source in [
        "(macrolet ((m () (qp))) (eq (m) (find-package \"COMMON-LISP\")))",
        "(macrolet ((m () (list 'quote (qp)))) (eq (m) (find-package \"COMMON-LISP\")))",
    ] {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), "T");
    }
    Ok(())
}

#[test]
fn quoted_lists_preserve_package_identity() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(make-package \"PPN-TEST\")")?;
    runtime.eval("(defmacro quoted-packages () (let ((p (find-package \"PPN-TEST\"))) (list 'quote (list p p (find-package \"COMMON-LISP\")))))")?;
    let value = runtime.eval("(let ((x (quoted-packages))) (and (eq (first x) (find-package \"PPN-TEST\")) (eq (first x) (second x)) (eq (third x) (find-package \"COMMON-LISP\"))))")?;
    assert_eq!(runtime.format_result(value), "T");
    Ok(())
}

#[test]
fn deleted_package_literal_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *ppn-deleted* (make-package \"PPN-DELETED\")) (delete-package *ppn-deleted*) (defmacro quoted-deleted () (list 'quote *ppn-deleted*))")?;
    let Err(error) = runtime.eval("(quoted-deleted)") else {
        panic!("deleted package was accepted");
    };
    assert!(format!("{error:?}").contains("DeletedPackageLiteral"));
    Ok(())
}

#[test]
fn a_symbol_of_a_deleted_package_keeps_its_identity() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(make-package \"PPN-HOME\") (make-package \"PPN-OTHER\") \
         (defvar *ppn-symbol* (intern \"BAR\" \"PPN-HOME\")) \
         (delete-package \"PPN-HOME\") (make-package \"PPN-HOME\")",
    )?;
    for (source, expected) in [
        ("(eq *ppn-symbol* (eval (list 'quote *ppn-symbol*)))", "T"),
        (
            "(eq *ppn-symbol* (eval (list 'quote (intern \"BAR\" \"PPN-HOME\"))))",
            "NIL",
        ),
        (
            "(progn (eval (list 'defun *ppn-symbol* '() 7)) (funcall *ppn-symbol*))",
            "7",
        ),
        (
            "(progn (eval (list 'defmacro *ppn-symbol* '() 8)) (eval (list *ppn-symbol*)))",
            "8",
        ),
        (
            "(handler-case (eval (list 'export (list 'quote *ppn-symbol*) \"PPN-OTHER\")) \
               (package-error () 'package-error) \
               (error (condition) condition))",
            "PACKAGE-ERROR",
        ),
    ] {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn compile_file_and_fasl_load_resolve_package_literals() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-ppn-{}.lisp", std::process::id()));
    std::fs::write(
        &path,
        "(defmacro ppn-fasl-package () (list 'quote (find-package \"COMMON-LISP\"))) (defun ppn-fasl-value () (ppn-fasl-package))",
    )?;
    let mut runtime = Runtime::new()?;
    runtime.compile_file(&path)?;
    runtime.load_file(path.with_extension("fasl"))?;
    let value = runtime.eval("(eq (ppn-fasl-value) (find-package \"COMMON-LISP\"))")?;
    assert_eq!(runtime.format_result(value), "T");
    std::fs::remove_file(&path)?;
    std::fs::remove_file(path.with_extension("fasl"))?;
    Ok(())
}
