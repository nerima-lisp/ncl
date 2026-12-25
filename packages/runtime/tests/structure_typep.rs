//! `TYPEP` of a structure name, alone and inside compound specifiers.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_runtime::Runtime;

fn evaluate(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime.eval(source).expect(source);
    runtime.format_result(value)
}

#[test]
fn typep_answers_structure_names() {
    let mut runtime = Runtime::new().expect("runtime");
    for definition in [
        "(defstruct base a)",
        "(defstruct (kid (:include base)) b)",
        "(defstruct other c)",
    ] {
        evaluate(&mut runtime, definition);
    }
    let answers = evaluate(
        &mut runtime,
        "(list (typep (make-kid) 'base)
               (typep (make-base) 'kid)
               (typep (make-other) 'base)
               (typep 5 'base)
               (typep (make-base) '(or other base))
               (typep (make-base) '(not base))
               (typep (make-base) 'structure-object)
               (typep (make-base) 't))",
    );
    assert_eq!(answers, "(T NIL NIL NIL T NIL T T)");

    for form in [
        "(defstruct gone)",
        "(defstruct alias)",
        "(defparameter *gone* (make-gone))",
        "(setf (find-class 'gone) nil)",
        "(setf (find-class 'alias) (find-class 'base))",
    ] {
        evaluate(&mut runtime, form);
    }
    let answers = evaluate(
        &mut runtime,
        "(list (typep *gone* 'gone) (typep (make-base) 'alias))",
    );
    assert_eq!(answers, "(NIL T)");

    evaluate(&mut runtime, "(deftype other () 'integer)");
    let answers = evaluate(
        &mut runtime,
        "(list (typep 5 'other) (typep (make-base) 'other))",
    );
    assert_eq!(answers, "(T NIL)");
}
