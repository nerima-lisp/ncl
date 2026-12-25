use crate::{Runtime, RuntimeError};
use ncl_ir::{FunctionBuilder, FunctionId, OpKind, Param, Terminator, Ty, ValueId};
use std::{fs, path::PathBuf};

fn source_file(name: &str, source: &str) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("ncl-{name}-{}.lisp", std::process::id()));
    fs::write(&path, source)?;
    Ok(path)
}

#[test]
fn compile_file_reports_a_source_it_cannot_read() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let source = source_file("unreadable", "(")?;
    let compiled = runtime.compile_file(&source);
    fs::remove_file(&source)?;
    assert!(compiled.is_err());
    Ok(())
}

#[test]
fn compile_file_reports_an_unbound_package_variable() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let source = source_file("unbound-package", "1")?;
    runtime.eval("(makunbound '*package*)")?;
    let compiled = runtime.compile_file(&source);
    fs::remove_file(&source)?;
    assert!(compiled.is_err());
    Ok(())
}

#[test]
fn a_nested_function_the_backend_rejects_fails_the_form() -> Result<(), Box<dyn std::error::Error>>
{
    let mut builder = FunctionBuilder::new(
        FunctionId(7),
        "unsupported-car",
        vec![Param {
            name: "value".into(),
            ty: Ty::Word,
        }],
        vec![Ty::Word],
    );
    let result = builder.push_op(
        OpKind::Prim {
            op: ncl_ir::Prim::Car,
            args: vec![ValueId(0), ValueId(0)],
            condition: None,
        },
        &[Ty::Word],
    )?[0];
    builder.terminate(Terminator::Return {
        values: vec![result],
    })?;
    let function = builder.finish();
    let mut runtime = Runtime::with_options_and_pass_runner(
        crate::optimization::RuntimeOptions::default(),
        move |passes, module| {
            let report = passes.run(module)?;
            if let Some(nested) = module.functions.get_mut(1) {
                *nested = function.clone();
            }
            Ok(report)
        },
    )?;
    let failed = runtime.eval("(function (lambda () 42))");
    assert!(matches!(failed, Err(RuntimeError::Native(_))), "{failed:?}");
    Ok(())
}
