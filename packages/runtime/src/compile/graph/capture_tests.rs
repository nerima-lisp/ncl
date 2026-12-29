use super::{Capture, Graph, Node, Restore};
use crate::{Runtime, RuntimeError};
use ncl_object::{
    HeapRootedWord, Package, Word, simple_vector_ref, symbol_function, symbol_package,
};

#[test]
fn capture_rejects_excessive_vector_depth() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let deep = runtime.eval(
        "(loop with value = 0 repeat 256 do (setf value (vector value)) finally (return value))",
    )?;
    let deep = HeapRootedWord::new(&runtime.context, deep)?;
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
    assert!(matches!(
        runtime.with_evaluator_access(|runtime| capture.form(runtime, deep.get())),
        Err(RuntimeError::Native(message)) if message == "FASL object graph nesting exceeds 256"
    ));

    let shallow = runtime.eval(
        "(loop with value = 0 repeat 255 do (setf value (vector value)) finally (return value))",
    )?;
    let shallow = HeapRootedWord::new(&runtime.context, shallow)?;
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
    runtime.with_evaluator_access(|runtime| capture.form(runtime, shallow.get()))?;
    Ok(())
}

#[test]
fn pathname_literal_round_trips_through_capture_and_restore()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let original = runtime.eval("#p\"sample.lisp\"")?;
    let original = HeapRootedWord::new(&runtime.context, original)?;
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
    runtime.with_evaluator_access(|runtime| capture.form(runtime, original.get()))?;
    let graph = capture.finish();
    assert!(
        graph
            .nodes
            .iter()
            .any(|node| matches!(node, Node::Pathname(_)))
    );
    let graph = Graph::decode(&graph.encode()?)?;
    let mut restore =
        runtime.with_evaluator_access(|evaluation| Restore::new(evaluation, graph))?;
    let restored = runtime.with_evaluator_access(|runtime| restore.form(runtime, 0))?;
    assert_eq!(
        runtime.format_result(restored),
        runtime.format_result(original.get())
    );
    Ok(())
}

#[test]
fn initialization_restores_nested_literals_and_self_reference()
-> Result<(), Box<dyn std::error::Error>> {
    let path =
        std::env::temp_dir().join(format!("ncl-fasl-nested-init-{}.lisp", std::process::id()));
    let source = "
        (eval-when (:compile-toplevel :load-toplevel :execute)
          (defclass nested-init-item () ((value :initform nil)))
          (defmethod make-load-form ((item nested-init-item) &optional environment)
            (declare (ignore environment))
            (values '(make-instance 'nested-init-item)
                    `(setf (slot-value ',item 'value)
                           ',(vector 2/3 #C(2 3) #p\"sample.lisp\" item)))))
        (defparameter *nested-init-loaded* #.(make-instance 'nested-init-item))";
    std::fs::write(&path, source)?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime.compile_file(&path)?;
    let loaded = runtime.load_file(&fasl);
    std::fs::remove_file(path)?;
    std::fs::remove_file(fasl)?;
    loaded?;
    let result = runtime.eval(
        "(let ((v (slot-value *nested-init-loaded* 'value)))
           (and (= (aref v 0) 2/3)
                (= (aref v 1) #C(2 3))
                (equal (aref v 2) #p\"sample.lisp\")
                (eq (aref v 3) *nested-init-loaded*)))",
    )?;
    assert_eq!(runtime.format_result(result), "T");
    Ok(())
}

#[test]
fn restore_rejects_invalid_values_and_excessive_depth() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut deep = (1..=256)
        .map(|id| Node::Vector(vec![id]))
        .collect::<Vec<_>>();
    deep.push(Node::Nil);
    for nodes in [
        vec![Node::Fixnum(i64::MAX)],
        vec![Node::Package("NCL-NONEXISTENT-FASL-PACKAGE".into())],
        vec![Node::Symbol {
            package: Some("NCL-NONEXISTENT-FASL-PACKAGE".into()),
            name: "X".into(),
        }],
        deep,
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes,
        };
        let graph = Graph::decode(&graph.encode()?)?;
        let mut restore =
            runtime.with_evaluator_access(|evaluation| Restore::new(evaluation, graph))?;
        assert!(
            runtime
                .with_evaluator_access(|runtime| restore.form(runtime, 0))
                .is_err()
        );
    }
    let graph = Graph {
        forms: vec![0],
        nodes: vec![Node::Nil],
    };
    let mut restore =
        runtime.with_evaluator_access(|evaluation| Restore::new(evaluation, graph))?;
    assert!(
        runtime
            .with_evaluator_access(|runtime| restore.form(runtime, u32::MAX))
            .is_err()
    );
    Ok(())
}

#[test]
fn literal_vector_round_trips_numbers_packages_and_shared_symbols()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let original = runtime.eval(
        "(let ((symbol (make-symbol \"SHARED\")))
           (vector #\\A 123456789012345678901234567890 1.5d0 2/3 #C(2 3)
                   (find-package \"COMMON-LISP\") symbol symbol))",
    )?;
    let original = HeapRootedWord::new(&runtime.context, original)?;
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
    runtime.with_evaluator_access(|runtime| capture.form(runtime, original.get()))?;
    let bytes = capture.finish().encode()?;
    let mut restore = runtime
        .with_evaluator_access(|evaluation| Restore::new(evaluation, Graph::decode(&bytes)?))?;
    let id = *restore.forms().first().ok_or("missing form")?;
    let restored = runtime.with_evaluator_access(|runtime| restore.form(runtime, id))?;
    let restored = HeapRootedWord::new(&runtime.context, restored)?;
    for index in 0..5 {
        let before = simple_vector_ref(&runtime.context, original.get(), index)?;
        let after = simple_vector_ref(&runtime.context, restored.get(), index)?;
        assert_eq!(runtime.format_result(before), runtime.format_result(after));
    }
    let package = simple_vector_ref(&runtime.context, restored.get(), 5)?;
    assert_eq!(
        package,
        simple_vector_ref(&runtime.context, original.get(), 5)?
    );
    let symbol = simple_vector_ref(&runtime.context, restored.get(), 6)?;
    assert_eq!(
        symbol,
        simple_vector_ref(&runtime.context, restored.get(), 7)?
    );
    assert_eq!(symbol_package(&runtime.context, symbol)?, Word::NIL);
    Ok(())
}

#[test]
fn literal_vector_can_refer_to_itself() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let vector = runtime.eval("(let ((v (vector nil))) (setf (aref v 0) v) v)")?;
    let vector = HeapRootedWord::new(&runtime.context, vector)?;
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
    runtime.with_evaluator_access(|runtime| capture.form(runtime, vector.get()))?;
    let bytes = capture.finish().encode()?;
    let mut restore = runtime
        .with_evaluator_access(|evaluation| Restore::new(evaluation, Graph::decode(&bytes)?))?;
    let id = *restore.forms().first().ok_or("missing form")?;
    let restored = runtime.with_evaluator_access(|runtime| restore.form(runtime, id))?;
    assert_eq!(simple_vector_ref(&runtime.context, restored, 0)?, restored);
    Ok(())
}

#[test]
fn literal_graph_operations_report_allocation_failures_and_recover()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let object = runtime.eval(
        "(vector 123456789012345678901234567890 2/3 \"literal\" '(1 2 3) #p\"sample.lisp\")",
    )?;
    let object = HeapRootedWord::new(&runtime.context, object)?;
    let mut capture_failures = 0;
    let mut encoded = None;
    for count in 0..2048 {
        let mut capture = runtime.with_evaluator_access(Capture::new)?;
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(count)
            .map_err(ncl_object::ObjectError::from)?;
        let result = runtime.with_evaluator_access(|runtime| capture.form(runtime, object.get()));
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ncl_object::ObjectError::from)?;
        if result.is_ok() {
            encoded = Some(capture.finish().encode()?);
            break;
        }
        capture_failures += 1;
    }
    assert!(capture_failures > 0);
    let bytes = encoded.ok_or("capture did not recover")?;
    let mut restore_failures = 0;
    let mut restored = false;
    for count in 0..2048 {
        let mut restore = runtime
            .with_evaluator_access(|evaluation| Restore::new(evaluation, Graph::decode(&bytes)?))?;
        let id = *restore.forms().first().ok_or("missing form")?;
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(count)
            .map_err(ncl_object::ObjectError::from)?;
        let result = runtime.with_evaluator_access(|runtime| restore.form(runtime, id));
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ncl_object::ObjectError::from)?;
        if let Ok(value) = result {
            assert_eq!(
                runtime.format_result(value),
                runtime.format_result(object.get())
            );
            restored = true;
            break;
        }
        restore_failures += 1;
    }
    assert!(restore_failures > 0);
    assert!(restored, "restore did not recover");
    Ok(())
}

#[test]
fn named_class_load_form_restores_the_same_class() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defclass capture-class-item () ())")?;
    let class = runtime.eval("(find-class 'capture-class-item)")?;
    let class = HeapRootedWord::new(&runtime.context, class)?;
    let (creation, values) = runtime.with_evaluator_access(|runtime| {
        super::capture::call(runtime, "MAKE-LOAD-FORM", &[class.get()])
    })?;
    let creation = HeapRootedWord::new(&runtime.context, creation)?;
    assert!(
        values
            .as_slice()
            .get(1)
            .is_none_or(|value| *value == Word::NIL),
        "class initialization value: {:?}",
        values.as_slice()
    );
    let restored = runtime.with_evaluator_access(|runtime| runtime.eval_form(creation.get()))?;
    assert_eq!(restored, class.get());
    Ok(())
}

#[test]
fn make_load_form_call_keeps_both_values() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(defclass capture-values-item () ())
         (defmethod make-load-form ((item capture-values-item) &optional environment)
           (declare (ignore item environment))
           (values '(list :created) '(list :initialized)))",
    )?;
    let direct = runtime
        .eval("(multiple-value-list (make-load-form (make-instance 'capture-values-item)))")?;
    assert_eq!(
        runtime.format_result(direct),
        "((LIST :CREATED) (LIST :INITIALIZED))"
    );
    let package = runtime
        .object
        .find_package(&runtime.context, "COMMON-LISP")
        .ok_or("missing COMMON-LISP")?;
    let symbol = Package::from_word(package)
        .intern(&mut runtime.context, &runtime.object, "MAKE-LOAD-FORM")?
        .0;
    let current = symbol_function(&runtime.context, symbol)?;
    let registered = runtime
        .object
        .function(&mut runtime.context, "COMMON-LISP", "MAKE-LOAD-FORM")
        .ok_or("missing MAKE-LOAD-FORM")?;
    assert_eq!(current, registered, "MAKE-LOAD-FORM function differs");
    let object = runtime.eval("(make-instance 'capture-values-item)")?;
    let object = HeapRootedWord::new(&runtime.context, object)?;
    let (explicit, explicit_values) = runtime.with_evaluator_access(|runtime| {
        super::capture::call(runtime, "MAKE-LOAD-FORM", &[object.get(), Word::NIL])
    })?;
    let explicit = HeapRootedWord::new(&runtime.context, explicit)?;
    let explicit_initialization = HeapRootedWord::new(
        &runtime.context,
        *explicit_values
            .as_slice()
            .get(1)
            .ok_or("missing second value with explicit environment")?,
    )?;
    assert_eq!(runtime.format_result(explicit.get()), "(LIST :CREATED)");
    assert_eq!(
        runtime.format_result(explicit_initialization.get()),
        "(LIST :INITIALIZED)"
    );
    let (creation, values) = runtime.with_evaluator_access(|runtime| {
        super::capture::call(runtime, "MAKE-LOAD-FORM", &[object.get()])
    })?;
    let creation = HeapRootedWord::new(&runtime.context, creation)?;
    let initialization = HeapRootedWord::new(
        &runtime.context,
        *values.as_slice().get(1).ok_or("missing second value")?,
    )?;
    assert_eq!(runtime.format_result(creation.get()), "(LIST :CREATED)");
    assert_eq!(
        runtime.format_result(initialization.get()),
        "(LIST :INITIALIZED)"
    );
    Ok(())
}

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
    let mut capture = runtime.with_evaluator_access(Capture::new)?;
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

#[test]
fn file_capture_keeps_a_read_time_instance() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-fasl-instance-{}.lisp", std::process::id()));
    let source = "
        (eval-when (:compile-toplevel :load-toplevel :execute)
          (defclass file-capture-item () ())
          (defmethod make-load-form ((item file-capture-item) &optional environment)
            (declare (ignore item environment))
            (incf *file-capture-calls*)
            '(make-instance 'file-capture-item)))
        (eval-when (:compile-toplevel)
          (defparameter *file-capture-object* (make-instance 'file-capture-item)))
        (defparameter *file-capture-loaded* #.*file-capture-object*)";
    std::fs::write(&path, source)?;
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *file-capture-calls* 0)")?;
    let (fasl, _) = runtime.compile_file(&path)?;
    let bytes = std::fs::read(&fasl)?;
    let image = ncl_objfile::FaslReader::read(&bytes, super::super::host_architecture(), 0)?;
    let graph = super::super::decode_payload(&image.sections.debug)?;
    let instances = graph
        .nodes
        .iter()
        .filter(|node| matches!(node, Node::Instance { .. }))
        .count();
    let calls = runtime.eval("*file-capture-calls*")?;
    let calls = runtime.format_result(calls);
    std::fs::remove_file(path)?;
    std::fs::remove_file(fasl)?;
    assert_eq!(
        instances, 1,
        "captured instance count; method calls: {calls}"
    );
    assert_eq!(calls, "1");
    Ok(())
}

#[test]
fn file_load_initializes_a_read_time_instance() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-fasl-init-{}.lisp", std::process::id()));
    let source = "
        (eval-when (:compile-toplevel :load-toplevel :execute)
          (defvar *file-init-events* nil)
          (defclass file-init-item () ((value :initform nil)))
          (defmethod make-load-form ((item file-init-item) &optional environment)
            (declare (ignore environment))
            (values '(progn (push :create *file-init-events*) (make-instance 'file-init-item))
                    `(progn (push :init *file-init-events*) (setf (slot-value ',item 'value) 42)))))
        (eval-when (:compile-toplevel)
          (defparameter *file-init-object* (make-instance 'file-init-item)))
        (defparameter *file-init-loaded* #.*file-init-object*)";
    std::fs::write(&path, source)?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime.compile_file(&path)?;
    let image = ncl_objfile::FaslReader::read(
        &std::fs::read(&fasl)?,
        super::super::host_architecture(),
        0,
    )?;
    let graph = super::super::decode_payload(&image.sections.debug)?;
    let mut pending = vec![*graph.forms.last().ok_or("missing final form")?];
    let mut seen = vec![false; graph.nodes.len()];
    let mut reachable = Vec::new();
    while let Some(id) = pending.pop() {
        let index = usize::try_from(id)?;
        let visited = seen.get_mut(index).ok_or("invalid node")?;
        if *visited {
            continue;
        }
        *visited = true;
        let node = graph.nodes.get(index).ok_or("invalid node")?;
        reachable.push(format!("{id}: {node:?}"));
        match node {
            Node::Cons(car, cdr) => pending.extend([*car, *cdr]),
            Node::Instance {
                creation,
                initialization,
            } => {
                pending.push(*creation);
                pending.extend(initialization);
            }
            _ => {}
        }
    }
    runtime.eval("(progn (push :direct *file-init-events*) 42)")?;
    let direct = runtime.eval("*file-init-events*")?;
    assert_eq!(runtime.format_result(direct), "(:DIRECT)");
    runtime.eval("(setf *file-init-events* nil)")?;
    let loaded = runtime.load_file(&fasl);
    let events = runtime.eval("(reverse *file-init-events*)")?;
    let events = runtime.format_result(events);
    std::fs::remove_file(path)?;
    std::fs::remove_file(fasl)?;
    if let Err(error) = loaded {
        return Err(format!("load: {error}; events: {events}").into());
    }
    let value = runtime.eval(
        "(if (typep *file-init-loaded* 'file-init-item)
             (slot-value *file-init-loaded* 'value)
             :not-an-instance)",
    )?;
    let value = runtime.format_result(value);
    assert_eq!(
        events, "(:CREATE :INIT)",
        "loaded value: {value}; reachable nodes: {reachable:?}"
    );
    assert_eq!(value, "42");
    Ok(())
}

#[test]
fn file_load_restores_the_class_in_an_instance_creation_form()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("ncl-fasl-class-{}.lisp", std::process::id()));
    let source = "
        (eval-when (:compile-toplevel :load-toplevel :execute)
          (defclass file-class-item () ((value :initarg :value :reader file-class-value)))
          (defmethod make-load-form ((item file-class-item) &optional environment)
            (declare (ignore environment))
            `(make-instance ',(class-of item) :value ',(file-class-value item))))
        (defparameter *file-class-loaded* #.(make-instance 'file-class-item :value 42))";
    std::fs::write(&path, source)?;
    let mut runtime = Runtime::new()?;
    let (fasl, _) = runtime
        .compile_file(&path)
        .map_err(|error| format!("compile: {error}"))?;
    let loaded = runtime
        .load_file(&fasl)
        .map_err(|error| format!("load: {error}"));
    std::fs::remove_file(path)?;
    std::fs::remove_file(fasl)?;
    loaded?;
    let result = runtime.eval(
        "(and (typep *file-class-loaded* 'file-class-item) (file-class-value *file-class-loaded*))",
    )?;
    assert_eq!(runtime.format_result(result), "42");
    Ok(())
}
