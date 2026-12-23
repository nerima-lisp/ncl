//! Integration tests for the CONSTANTP function.
use ncl_runtime::Runtime;

#[test]
fn constantp_recognizes_constant_forms() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defconstant +answer+ 42)")?;
    runtime.eval("(defvar *changing* 1)")?;
    for (source, expected) in [
        ("(constantp 1)", "T"),
        ("(constantp 1.5)", "T"),
        ("(constantp \"a\")", "T"),
        ("(constantp #\\a)", "T"),
        ("(constantp #(1 2))", "T"),
        ("(constantp nil)", "T"),
        ("(constantp t)", "T"),
        ("(constantp (intern \"T\" \"COMMON-LISP\"))", "T"),
        ("(constantp :key)", "T"),
        ("(constantp '+answer+)", "T"),
        ("(constantp 'pi)", "T"),
        ("(constantp 'most-positive-fixnum)", "T"),
        ("(constantp ''x)", "T"),
        ("(constantp '(quote (a b)) nil)", "T"),
        ("(constantp '*changing*)", "NIL"),
        ("(constantp 'free-variable)", "NIL"),
        ("(constantp (make-symbol \"LOOSE\"))", "NIL"),
        ("(constantp '(+ 1 2))", "NIL"),
        ("(constantp '(quote))", "NIL"),
        ("(constantp '(quote a b))", "NIL"),
        ("(funcall #'constantp 1)", "T"),
    ] {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn constantp_survives_moving_collection() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval("(list (constantp ''x) (constantp :k) (constantp (list 'f)))")?;
    assert_eq!(runtime.format_result(value), "(T T NIL)");
    Ok(())
}
