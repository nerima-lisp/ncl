use super::{Graph, Node};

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
