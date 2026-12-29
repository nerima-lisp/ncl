use super::{Capture, Graph, Node, Restore};
use crate::{Runtime, RuntimeError};
use ncl_object::hash_table::{HashTest, Weakness};
use ncl_object::{ArrayElementType, HeapRootedWord};

#[test]
fn shared_creation_graph_is_walked_in_linear_work() -> Result<(), Box<dyn std::error::Error>> {
    let width: u32 = 24;
    let mut nodes = vec![Node::Nil];
    nodes.extend((0..width).map(|_| Node::Instance {
        creation: 0,
        initialization: None,
    }));
    let vector = u32::try_from(nodes.len())?;
    nodes.push(Node::Vector((1..=width).collect()));
    nodes.extend((0..width).map(|_| Node::Instance {
        creation: vector,
        initialization: None,
    }));
    let graph = Graph {
        forms: vec![],
        nodes,
    };
    let mut visits = 0;
    graph.validate_creation_dependencies(&mut visits)?;
    let nodes = graph.nodes.len();
    let edges = usize::try_from(width)? * 3;
    assert!(
        visits <= 4 * (nodes + edges),
        "{visits} visits for {nodes} nodes and {edges} edges"
    );
    Ok(())
}

#[test]
fn deep_creation_dependencies_do_not_recurse() {
    let mut nodes = vec![Node::Nil];
    for previous in 0..2048_u32 {
        nodes.push(Node::Vector(vec![previous]));
    }
    nodes.push(Node::Instance {
        creation: 2048,
        initialization: None,
    });
    let mut graph = Graph {
        forms: vec![],
        nodes,
    };
    assert!(graph.encode().is_ok());
    graph.nodes[0] = Node::Vector(vec![2049]);
    assert!(graph.encode().is_err());
}

#[test]
fn restore_rejects_a_direct_creation_cycle() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let graph = Graph {
        forms: vec![0],
        nodes: vec![Node::Instance {
            creation: 0,
            initialization: None,
        }],
    };
    let mut restore =
        runtime.with_evaluator_access(|evaluation| Restore::new(evaluation, graph))?;
    assert!(
        runtime
            .with_evaluator_access(|runtime| restore.form(runtime, 0))
            .is_err()
    );
    Ok(())
}

#[test]
fn instance_capture_and_restore_recover_from_allocation_failures()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(defclass failure-injected-item () ())
         (defmethod make-load-form ((item failure-injected-item) &optional environment)
           (declare (ignore item environment))
           (values '(make-instance 'failure-injected-item) '(values)))",
    )?;
    let object = runtime.eval("(make-instance 'failure-injected-item)")?;
    let object = HeapRootedWord::new(&runtime.context, object)?;
    let class = runtime.eval("(find-class 'failure-injected-item)")?;
    let class = HeapRootedWord::new(&runtime.context, class)?;
    let mut bytes = None;
    let mut failures = 0;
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
            bytes = Some(capture.finish().encode()?);
            break;
        }
        failures += 1;
    }
    assert!(failures > 0);
    let bytes = bytes.ok_or("capture did not recover")?;
    let mut failures = 0;
    let mut restored = false;
    for count in 0..2048 {
        let mut restore = runtime
            .with_evaluator_access(|evaluation| Restore::new(evaluation, Graph::decode(&bytes)?))?;
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(count)
            .map_err(ncl_object::ObjectError::from)?;
        let result = runtime.with_evaluator_access(|runtime| restore.form(runtime, 0));
        runtime
            .context
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ncl_object::ObjectError::from)?;
        if let Ok(value) = result {
            let value = HeapRootedWord::new(&runtime.context, value)?;
            let (matches, _) = runtime.with_evaluator_access(|runtime| {
                super::capture::call(runtime, "TYPEP", &[value.get(), class.get()])
            })?;
            assert_ne!(matches, ncl_object::Word::NIL);
            restored = true;
            break;
        }
        failures += 1;
    }
    assert!(failures > 0);
    assert!(restored, "restore did not recover");
    Ok(())
}

#[test]
fn restore_propagates_failing_creation_and_initialization_forms()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (creation, initialization) in [(1, None), (2, Some(1))] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![
                Node::Instance {
                    creation,
                    initialization,
                },
                Node::Symbol {
                    package: Some("COMMON-LISP-USER".into()),
                    name: "FASL-UNBOUND-INITIALIZATION-TEST".into(),
                },
                Node::Fixnum(42),
            ],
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
    Ok(())
}

#[test]
fn creation_dependencies_traverse_composite_nodes_and_reject_cycles()
-> Result<(), Box<dyn std::error::Error>> {
    let mut graph = Graph {
        forms: vec![0],
        nodes: vec![
            Node::Instance {
                creation: 2,
                initialization: None,
            },
            Node::Instance {
                creation: 8,
                initialization: None,
            },
            Node::Vector(vec![3, 4, 5, 6, 7]),
            Node::Pathname([8; 6]),
            Node::Cons(1, 8),
            Node::Ratio(9, 10),
            Node::Complex(9, 10),
            Node::Vector(vec![8, 8]),
            Node::Nil,
            Node::Fixnum(1),
            Node::Fixnum(2),
        ],
    };
    assert_eq!(Graph::decode(&graph.encode()?)?, graph);
    *graph.nodes.get_mut(1).ok_or("missing instance")? = Node::Instance {
        creation: 0,
        initialization: None,
    };
    assert!(graph.encode().is_err());
    Ok(())
}

#[test]
fn capture_rejects_logical_pathnames_and_functions() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        (
            "(progn (setf (logical-pathname-translations \"FASLHOST\") nil) (logical-pathname \"FASLHOST:FILE.LISP\"))",
            "unsupported logical pathname literal",
        ),
        (
            "(function (lambda (x) x))",
            "unsupported FASL literal object",
        ),
    ] {
        let value = runtime.eval(source)?;
        let value = HeapRootedWord::new(&runtime.context, value)?;
        let mut capture = runtime.with_evaluator_access(Capture::new)?;
        let result = runtime.with_evaluator_access(|runtime| capture.form(runtime, value.get()));
        assert!(matches!(result, Err(RuntimeError::Native(message)) if message.contains(expected)));
    }
    Ok(())
}

#[test]
fn capture_rejects_unsupported_nested_functions() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for source in [
        "(list 1 (function (lambda (x) x)))",
        "(vector 1 (function (lambda (x) x)))",
    ] {
        let value = runtime.eval(source)?;
        let value = HeapRootedWord::new(&runtime.context, value)?;
        let mut capture = runtime.with_evaluator_access(Capture::new)?;
        let result = runtime.with_evaluator_access(|runtime| capture.form(runtime, value.get()));
        assert!(
            matches!(result, Err(RuntimeError::Native(message)) if message.contains("unsupported FASL literal object"))
        );
    }
    Ok(())
}

#[test]
fn rejects_invalid_character_tag_string_and_trailing_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let character = Graph {
        forms: vec![0],
        nodes: vec![Node::Character('A')],
    };
    let mut bytes = character.encode()?;
    bytes
        .get_mut(13..17)
        .ok_or("missing character")?
        .copy_from_slice(&0x11_0000_u32.to_le_bytes());
    assert!(Graph::decode(&bytes).is_err());

    let string = Graph {
        forms: vec![0],
        nodes: vec![Node::String("x".into())],
    };
    let bytes = string.encode()?;
    let mut invalid_utf8 = bytes.clone();
    *invalid_utf8.last_mut().ok_or("missing string")? = 0xff;
    assert!(Graph::decode(&invalid_utf8).is_err());
    let mut unknown_tag = bytes.clone();
    *unknown_tag.get_mut(12).ok_or("missing tag")? = 0xff;
    assert!(Graph::decode(&unknown_tag).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert!(Graph::decode(&trailing).is_err());
    Ok(())
}

#[test]
fn rejects_invalid_node_flags_and_numeric_references() -> Result<(), Box<dyn std::error::Error>> {
    let nodes = [
        Node::Symbol {
            package: None,
            name: "X".to_owned(),
        },
        Node::Instance {
            creation: 1,
            initialization: None,
        },
        Node::Bignum {
            negative: false,
            limbs: vec![1],
        },
    ];
    for node in nodes {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![node, Node::Nil],
        };
        let mut bytes = graph.encode()?;
        let tag = *bytes.get(12).ok_or("missing tag")?;
        let flag = if tag == 8 { 17 } else { 13 };
        *bytes.get_mut(flag).ok_or("missing flag")? = 2;
        assert!(Graph::decode(&bytes).is_err());
    }
    for node in [Node::Ratio(1, 2), Node::Complex(1, 2)] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![node, Node::Nil, Node::Fixnum(0)],
        };
        assert!(graph.encode().is_err());
    }
    Ok(())
}

#[test]
fn rejects_truncated_node_payloads_and_out_of_range_edges() -> Result<(), Box<dyn std::error::Error>>
{
    let nodes = [
        Node::Fixnum(42),
        Node::Character('λ'),
        Node::Symbol {
            package: Some("COMMON-LISP".into()),
            name: "CAR".into(),
        },
        Node::String("text".into()),
        Node::Cons(1, 2),
        Node::Vector(vec![1, 2]),
        Node::Instance {
            creation: 1,
            initialization: Some(2),
        },
        Node::Pathname([1, 1, 1, 1, 1, 2]),
        Node::Package("COMMON-LISP".into()),
        Node::Bignum {
            negative: true,
            limbs: vec![1, 2],
        },
        Node::Double(1.5_f64.to_bits()),
        Node::Ratio(1, 2),
        Node::Complex(1, 2),
        Node::Array {
            element_type: ArrayElementType::T,
            dimensions: vec![2],
            adjustable: true,
            fill_pointer: Some(1),
            displacement: None,
            simple: false,
            elements: vec![1, 2],
        },
        Node::HashTable {
            test: HashTest::Eql,
            weakness: Weakness::None,
            rehash_size: 1,
            rehash_threshold: 2,
            entries: vec![(1, 2)],
        },
    ];
    for node in nodes {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![node, Node::Fixnum(1), Node::Fixnum(2)],
        };
        let bytes = graph.encode()?;
        for end in 0..bytes.len() {
            assert!(
                Graph::decode(&bytes[..end]).is_err(),
                "truncation at {end} of {:?}",
                graph.nodes[0]
            );
        }
    }
    for (node, offsets) in [
        (Node::Cons(1, 2), vec![13, 17]),
        (Node::Vector(vec![1, 2]), vec![17, 21]),
        (
            Node::Instance {
                creation: 1,
                initialization: Some(2),
            },
            vec![13, 18],
        ),
        (
            Node::Pathname([1, 1, 1, 1, 1, 2]),
            vec![13, 17, 21, 25, 29, 33],
        ),
        (Node::Ratio(1, 2), vec![13, 17]),
        (Node::Complex(1, 2), vec![13, 17]),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![node, Node::Fixnum(1), Node::Fixnum(2)],
        };
        let bytes = graph.encode()?;
        for offset in offsets {
            let mut invalid = bytes.clone();
            invalid
                .get_mut(offset..offset + 4)
                .ok_or("missing edge")?
                .copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(
                Graph::decode(&invalid).is_err(),
                "edge at {offset} of {:?}",
                graph.nodes[0]
            );
        }
    }
    Ok(())
}

#[test]
fn rejects_forged_counts_before_allocating() -> Result<(), Box<dyn std::error::Error>> {
    for (node, offsets) in [
        (Node::Vector(vec![1]), vec![0, 4, 13]),
        (
            Node::Bignum {
                negative: false,
                limbs: vec![1],
            },
            vec![14],
        ),
        (Node::String("x".into()), vec![13]),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![node, Node::Nil],
        };
        let bytes = graph.encode()?;
        for offset in offsets {
            let mut forged = bytes.clone();
            forged
                .get_mut(offset..offset + 4)
                .ok_or("missing count")?
                .copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(Graph::decode(&forged).is_err(), "count at {offset}");
        }
    }
    Ok(())
}

#[test]
fn rejects_numeric_kind_mismatches_in_encoded_graphs() -> Result<(), Box<dyn std::error::Error>> {
    for (tag, first, second) in [
        (13, Node::Nil, Node::Fixnum(1)),
        (13, Node::Fixnum(1), Node::Nil),
        (13, Node::Fixnum(1), Node::Fixnum(0)),
        (13, Node::Fixnum(1), Node::Fixnum(-1)),
        (
            13,
            Node::Fixnum(1),
            Node::Bignum {
                negative: true,
                limbs: vec![1],
            },
        ),
        (
            13,
            Node::Fixnum(1),
            Node::Bignum {
                negative: false,
                limbs: vec![0],
            },
        ),
        (14, Node::Nil, Node::Fixnum(1)),
        (14, Node::Fixnum(1), Node::Nil),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![Node::Cons(1, 2), first, second],
        };
        let mut bytes = graph.encode()?;
        *bytes.get_mut(12).ok_or("missing tag")? = tag;
        assert!(
            Graph::decode(&bytes).is_err(),
            "invalid numeric graph: {graph:?}"
        );
    }
    Ok(())
}
