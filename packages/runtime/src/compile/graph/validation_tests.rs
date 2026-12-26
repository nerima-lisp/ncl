use super::{Graph, Node};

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
