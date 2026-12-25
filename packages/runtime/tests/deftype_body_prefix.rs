//! Declarations and documentation at the head of a `DEFTYPE` body.

use ncl_runtime::Runtime;

#[test]
fn a_deftype_body_may_start_with_declarations_and_documentation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for definition in [
        "(deftype only-declared (n) (declare (ignore n)) 'fixnum)",
        "(deftype documented-first (n) \"doc\" (declare (ignore n)) 'fixnum)",
        "(deftype declared-first (n) (declare (ignore n)) \"doc\" 'fixnum)",
        "(deftype leaving (n) (declare (ignore n)) (return-from leaving 'fixnum))",
    ] {
        runtime.eval(definition)?;
    }
    for name in [
        "only-declared",
        "documented-first",
        "declared-first",
        "leaving",
    ] {
        for (object, expected) in [("5", "T"), ("\"five\"", "NIL")] {
            let value = runtime.eval(&format!("(typep {object} '({name} 3))"))?;
            assert_eq!(runtime.format_result(value), expected, "{name} {object}");
        }
    }
    Ok(())
}
