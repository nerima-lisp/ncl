//! Runtime FASL input and output boundaries.

use ncl_objfile::{Architecture, FaslReader, FaslWriter};
use ncl_runtime::{Runtime, RuntimeError};

#[test]
fn load_rejects_corrupt_runtime_payloads() -> Result<(), Box<dyn std::error::Error>> {
    let directory =
        std::env::temp_dir().join(format!("ncl-payload-boundaries-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    std::fs::write(&source, "42")?;
    let mut runtime = Runtime::new()?;
    let (path, _) = runtime.compile_file(&source)?;
    let architecture = if cfg!(target_arch = "x86_64") {
        Architecture::X86_64
    } else {
        Architecture::Aarch64
    };
    let mut image = FaslReader::read(&std::fs::read(&path)?, architecture, 0)?;
    let original = image.sections.debug.clone();
    runtime.load_file(&path)?;

    for (name, payload, expected) in [
        ("short", vec![], "invalid runtime FASL payload magic"),
        (
            "magic",
            {
                let mut p = original.clone();
                p[0] ^= 1;
                p
            },
            "invalid runtime FASL payload magic",
        ),
        (
            "version",
            {
                let mut p = original.clone();
                p[9..11].copy_from_slice(&1_u16.to_le_bytes());
                p
            },
            "unsupported runtime FASL payload version",
        ),
        (
            "length",
            {
                let mut p = original.clone();
                p[11] ^= 1;
                p
            },
            "invalid runtime FASL payload length",
        ),
        (
            "overflow",
            {
                let mut p = original.clone();
                p[11..19].copy_from_slice(&u64::MAX.to_le_bytes());
                p
            },
            if usize::BITS == 64 {
                "runtime FASL source length overflow"
            } else {
                "runtime FASL source is too large"
            },
        ),
        (
            "hash",
            {
                let mut p = original.clone();
                p[19] ^= 1;
                p
            },
            "runtime FASL source hash mismatch",
        ),
    ] {
        image.sections.debug = payload;
        std::fs::write(&path, FaslWriter::write(&image)?)?;
        assert!(
            matches!(runtime.load_file(&path), Err(RuntimeError::Native(message)) if message == expected),
            "{name}"
        );
    }
    std::fs::remove_file(path)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}

#[test]
fn compile_rejects_invalid_source_and_unwritable_output() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = std::env::temp_dir().join(format!("ncl-compile-errors-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    let output = source.with_extension("fasl");
    let mut runtime = Runtime::new()?;
    std::fs::write(&source, [0xff])?;
    assert!(
        matches!(runtime.compile_file(&source), Err(RuntimeError::Native(message)) if message == "source file is not valid UTF-8")
    );
    std::fs::write(&source, "42")?;
    std::fs::create_dir(&output)?;
    assert!(matches!(
        runtime.compile_file(&source),
        Err(RuntimeError::Io { .. })
    ));
    std::fs::remove_dir(output)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}

#[test]
fn compiled_container_graph_preserves_aliases_and_values() -> Result<(), Box<dyn std::error::Error>>
{
    let directory =
        std::env::temp_dir().join(format!("ncl-container-graph-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.lisp");
    std::fs::write(
        &source,
        r#"
        (defparameter *fasl-container-graph*
          '#.(let* ((base (make-array 2 :initial-contents '(11 42)))
                    (view (make-array 1 :displaced-to base :displaced-index-offset 1))
                    (table (make-hash-table :test 'equal)))
               (setf (gethash "answer" table) view)
               (vector base view table 2/3 #C(2 3))))
    "#,
    )?;
    let mut runtime = Runtime::new()?;
    let (output, _) = runtime.compile_file(&source)?;
    runtime.load_file(&output)?;
    let value = runtime.eval(
        r#"
        (let* ((graph *fasl-container-graph*)
               (base (aref graph 0))
               (view (aref graph 1))
               (table (aref graph 2)))
          (and (eq (array-displacement view) base)
               (eq (gethash "answer" table) view)
               (= (aref view 0) 42)
               (= (aref graph 3) 2/3)
               (= (aref graph 4) #C(2 3))))
    "#,
    )?;
    assert_eq!(runtime.format_result(value), "T");
    std::fs::remove_file(output)?;
    std::fs::remove_file(source)?;
    std::fs::remove_dir(directory)?;
    Ok(())
}
