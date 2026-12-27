use crate::RuntimeError;
use ncl_object::ArrayElementType;
use ncl_object::hash_table::{HashTest, Weakness};

mod capture;
#[cfg(test)]
mod capture_tests;
mod codec;
mod restore;
#[cfg(test)]
mod restore_tests;
mod validate;
#[cfg(test)]
mod validation_tests;
pub use capture::Capture;
pub use restore::Restore;

type Id = u32;

#[derive(Debug, PartialEq, Eq)]
pub struct Graph {
    pub forms: Vec<Id>,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Nil,
    True,
    Fixnum(i64),
    Character(char),
    Bignum {
        negative: bool,
        limbs: Vec<u32>,
    },
    Double(u64),
    Ratio(Id, Id),
    Complex(Id, Id),
    Symbol {
        package: Option<String>,
        name: String,
    },
    Package(String),
    String(String),
    Cons(Id, Id),
    Vector(Vec<Id>),
    Array {
        element_type: ArrayElementType,
        dimensions: Vec<u32>,
        adjustable: bool,
        fill_pointer: Option<u32>,
        displacement: Option<(Id, u32)>,
        simple: bool,
        elements: Vec<Id>,
    },
    HashTable {
        test: HashTest,
        weakness: Weakness,
        rehash_size: Id,
        rehash_threshold: Id,
        entries: Vec<(Id, Id)>,
    },
    Pathname([Id; 6]),
    Instance {
        creation: Id,
        initialization: Option<Id>,
    },
}

fn invalid() -> RuntimeError {
    RuntimeError::Native("invalid runtime FASL object graph".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Graph, Node};

    #[test]
    fn round_trip_keeps_shared_and_cyclic_references() -> Result<(), Box<dyn std::error::Error>> {
        let graph = Graph {
            forms: vec![0, 0],
            nodes: vec![Node::Cons(1, 0), Node::String("value".to_owned())],
        };
        assert_eq!(Graph::decode(&graph.encode()?)?, graph);
        Ok(())
    }

    #[test]
    fn round_trip_preserves_node_types() -> Result<(), Box<dyn std::error::Error>> {
        let graph = Graph {
            forms: vec![0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            nodes: vec![
                Node::Nil,
                Node::True,
                Node::Fixnum(-42),
                Node::Character('λ'),
                Node::Symbol {
                    package: Some("COMMON-LISP".to_owned()),
                    name: "CAR".to_owned(),
                },
                Node::Symbol {
                    package: None,
                    name: "UNINTERNED".to_owned(),
                },
                Node::String("text".to_owned()),
                Node::Vector(vec![0, 1, 2]),
                Node::Instance {
                    creation: 7,
                    initialization: Some(0),
                },
                Node::Instance {
                    creation: 7,
                    initialization: None,
                },
                Node::Pathname([0, 0, 7, 6, 6, 0]),
                Node::Package("COMMON-LISP".to_owned()),
                Node::Bignum {
                    negative: true,
                    limbs: vec![1, 2, 3],
                },
                Node::Double(1.5_f64.to_bits()),
                Node::Ratio(2, 16),
                Node::Complex(13, 14),
                Node::Fixnum(3),
            ],
        };
        assert_eq!(Graph::decode(&graph.encode()?)?, graph);
        Ok(())
    }

    #[test]
    fn rejects_truncation_and_invalid_references() -> Result<(), Box<dyn std::error::Error>> {
        let graph = Graph {
            forms: vec![0],
            nodes: vec![Node::Cons(0, 0)],
        };
        let bytes = graph.encode()?;
        for end in 0..bytes.len() {
            assert!(Graph::decode(&bytes[..end]).is_err());
        }
        let bad = Graph {
            forms: vec![1],
            nodes: vec![Node::Nil],
        };
        assert!(bad.encode().is_err());
        let cycle = Graph {
            forms: vec![0],
            nodes: vec![Node::Instance {
                creation: 0,
                initialization: None,
            }],
        };
        assert!(cycle.encode().is_err());
        let mut invalid = bytes;
        let last = invalid.last_mut().ok_or("empty graph")?;
        *last = 255;
        assert!(Graph::decode(&invalid).is_err());
        Ok(())
    }
}
