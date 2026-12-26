use super::{Capture, Node};
use crate::Runtime;
use ncl_object::HeapRootedWord;

#[test]
fn instance_capture_invokes_make_load_form_once() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(defvar *capture-calls* 0)
         (defclass capture-item () ())
         (defmethod make-load-form ((item capture-item) &optional environment)
           (declare (ignore item environment))
           (incf *capture-calls*)
           '(make-instance 'capture-item))",
    )?;
    let mut capture = Capture::new(&mut runtime)?;
    let object = runtime.eval("(make-instance 'capture-item)")?;
    let object = HeapRootedWord::new(&runtime.context, object)?;
    runtime.with_evaluator_access(|runtime| {
        capture.form(runtime, object.get())?;
        capture.form(runtime, object.get())
    })?;
    let graph = capture.finish();
    assert_eq!(
        graph
            .nodes
            .iter()
            .filter(|node| matches!(node, Node::Instance { .. }))
            .count(),
        1
    );
    let calls = runtime.eval("*capture-calls*")?;
    assert_eq!(runtime.format_result(calls), "1");
    Ok(())
}
