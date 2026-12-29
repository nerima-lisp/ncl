use super::{Graph, Node, Restore};
use crate::{Runtime, RuntimeError};
use ncl_object::hash_table::{HashTest, Weakness};
use ncl_object::{ArrayElementType, simple_vector_ref};

#[test]
fn restore_enforces_vector_nesting_limit() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for depth in [255_u32, 256] {
        let mut nodes = vec![Node::Fixnum(42)];
        nodes.extend((0..depth).map(|previous| Node::Vector(vec![previous])));
        let graph = Graph {
            forms: vec![depth],
            nodes,
        };
        let mut restore = runtime.with_evaluator_access(|evaluation| {
            Restore::new(evaluation, Graph::decode(&graph.encode()?)?)
        })?;
        let result = runtime.with_evaluator_access(|runtime| restore.form(runtime, depth));
        if depth == 255 {
            let mut value = result?;
            for _ in 0..depth {
                value = simple_vector_ref(&runtime.context, value, 0)?;
            }
            assert_eq!(value.as_fixnum(), Some(42));
        } else {
            assert!(
                matches!(result, Err(RuntimeError::Native(message)) if message == "FASL object graph nesting exceeds 256")
            );
        }
    }
    Ok(())
}

#[test]
fn restore_rejects_mismatched_specialized_array_elements() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    for (element_type, value) in [
        (ArrayElementType::Bit, Node::Fixnum(2)),
        (ArrayElementType::Character, Node::Fixnum(42)),
        (ArrayElementType::Fixnum, Node::Character('a')),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![
                Node::Array {
                    element_type,
                    dimensions: vec![1],
                    adjustable: false,
                    fill_pointer: None,
                    displacement: None,
                    simple: true,
                    elements: vec![1],
                },
                value,
            ],
        };
        let mut restore = runtime.with_evaluator_access(|evaluation| {
            Restore::new(evaluation, Graph::decode(&graph.encode()?)?)
        })?;
        assert!(
            runtime
                .with_evaluator_access(|runtime| restore.form(runtime, 0))
                .is_err(),
            "{element_type:?}"
        );
    }
    Ok(())
}

#[test]
fn validation_rejects_invalid_array_shapes() {
    for (dimensions, fill_pointer, displacement, simple, elements) in [
        (vec![2], None, None, false, vec![1]),
        (vec![1], Some(2), None, false, vec![1]),
        (vec![1, 1], Some(1), None, false, vec![1]),
        (vec![1], None, Some((2, 0)), false, vec![1]),
        (vec![1, 1], None, None, true, vec![1]),
        (vec![1], Some(1), None, true, vec![1]),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![
                Node::Array {
                    element_type: ArrayElementType::T,
                    dimensions,
                    adjustable: false,
                    fill_pointer,
                    displacement,
                    simple,
                    elements,
                },
                Node::Nil,
            ],
        };
        assert!(graph.encode().is_err(), "{graph:?}");
    }
}

#[test]
fn validation_rejects_invalid_hash_table_references() {
    for (size, threshold, entries) in [
        (1, 2, vec![]),
        (2, 1, vec![]),
        (2, 2, vec![(3, 2)]),
        (2, 2, vec![(2, 3)]),
    ] {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![
                Node::HashTable {
                    test: HashTest::Eql,
                    weakness: Weakness::None,
                    rehash_size: size,
                    rehash_threshold: threshold,
                    entries,
                },
                Node::Nil,
                Node::Fixnum(2),
            ],
        };
        assert!(graph.encode().is_err(), "{graph:?}");
    }
}
