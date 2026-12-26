use crate::RuntimeError;

mod capture;
#[cfg(test)]
mod capture_tests;
mod restore;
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
    Pathname([Id; 6]),
    Instance {
        creation: Id,
        initialization: Option<Id>,
    },
}

fn invalid() -> RuntimeError {
    RuntimeError::Native("invalid runtime FASL object graph".to_owned())
}

impl Graph {
    pub fn encode(&self) -> Result<Vec<u8>, RuntimeError> {
        self.validate()?;
        let mut out = Vec::new();
        write_len(&mut out, self.forms.len())?;
        write_len(&mut out, self.nodes.len())?;
        for id in &self.forms {
            write_u32(&mut out, *id);
        }
        for node in &self.nodes {
            match node {
                Node::Nil => out.push(0),
                Node::True => out.push(1),
                Node::Fixnum(value) => {
                    out.push(2);
                    out.extend_from_slice(&value.to_le_bytes());
                }
                Node::Character(value) => {
                    out.push(3);
                    write_u32(&mut out, u32::from(*value));
                }
                Node::Symbol { package, name } => {
                    out.push(4);
                    if let Some(package) = package {
                        out.push(1);
                        write_string(&mut out, package)?;
                    } else {
                        out.push(0);
                    }
                    write_string(&mut out, name)?;
                }
                Node::String(value) => {
                    out.push(5);
                    write_string(&mut out, value)?;
                }
                Node::Cons(car, cdr) => {
                    out.push(6);
                    write_u32(&mut out, *car);
                    write_u32(&mut out, *cdr);
                }
                Node::Vector(values) => {
                    out.push(7);
                    write_len(&mut out, values.len())?;
                    for value in values {
                        write_u32(&mut out, *value);
                    }
                }
                Node::Instance {
                    creation,
                    initialization,
                } => {
                    out.push(8);
                    write_u32(&mut out, *creation);
                    if let Some(initialization) = initialization {
                        out.push(1);
                        write_u32(&mut out, *initialization);
                    } else {
                        out.push(0);
                    }
                }
                Node::Pathname(parts) => {
                    out.push(9);
                    for part in parts {
                        write_u32(&mut out, *part);
                    }
                }
                Node::Package(name) => {
                    out.push(10);
                    write_string(&mut out, name)?;
                }
                Node::Bignum { negative, limbs } => {
                    out.push(11);
                    out.push(u8::from(*negative));
                    write_len(&mut out, limbs.len())?;
                    for limb in limbs {
                        write_u32(&mut out, *limb);
                    }
                }
                Node::Double(bits) => {
                    out.push(12);
                    out.extend_from_slice(&bits.to_le_bytes());
                }
                Node::Ratio(numerator, denominator) => {
                    out.push(13);
                    write_u32(&mut out, *numerator);
                    write_u32(&mut out, *denominator);
                }
                Node::Complex(real, imaginary) => {
                    out.push(14);
                    write_u32(&mut out, *real);
                    write_u32(&mut out, *imaginary);
                }
            }
        }
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, RuntimeError> {
        let mut input = Input { bytes, offset: 0 };
        let form_count = input.count(4)?;
        let node_count = input.count(1)?;
        let mut forms = Vec::with_capacity(form_count);
        for _ in 0..form_count {
            forms.push(input.u32()?);
        }
        let mut nodes = Vec::with_capacity(node_count);
        for _ in 0..node_count {
            let node = match input.byte()? {
                0 => Node::Nil,
                1 => Node::True,
                2 => Node::Fixnum(i64::from_le_bytes(input.array()?)),
                3 => Node::Character(char::from_u32(input.u32()?).ok_or_else(invalid)?),
                4 => {
                    let package = match input.byte()? {
                        0 => None,
                        1 => Some(input.string()?),
                        2..=u8::MAX => return Err(invalid()),
                    };
                    Node::Symbol {
                        package,
                        name: input.string()?,
                    }
                }
                5 => Node::String(input.string()?),
                6 => Node::Cons(input.u32()?, input.u32()?),
                7 => {
                    let count = input.count(4)?;
                    let mut values = Vec::with_capacity(count);
                    for _ in 0..count {
                        values.push(input.u32()?);
                    }
                    Node::Vector(values)
                }
                8 => {
                    let creation = input.u32()?;
                    let initialization = match input.byte()? {
                        0 => None,
                        1 => Some(input.u32()?),
                        2..=u8::MAX => return Err(invalid()),
                    };
                    Node::Instance {
                        creation,
                        initialization,
                    }
                }
                9 => Node::Pathname([
                    input.u32()?,
                    input.u32()?,
                    input.u32()?,
                    input.u32()?,
                    input.u32()?,
                    input.u32()?,
                ]),
                10 => Node::Package(input.string()?),
                11 => {
                    let negative = match input.byte()? {
                        0 => false,
                        1 => true,
                        2..=u8::MAX => return Err(invalid()),
                    };
                    let count = input.count(4)?;
                    let mut limbs = Vec::with_capacity(count);
                    for _ in 0..count {
                        limbs.push(input.u32()?);
                    }
                    Node::Bignum { negative, limbs }
                }
                12 => Node::Double(u64::from_le_bytes(input.array()?)),
                13 => Node::Ratio(input.u32()?, input.u32()?),
                14 => Node::Complex(input.u32()?, input.u32()?),
                15..=u8::MAX => return Err(invalid()),
            };
            nodes.push(node);
        }
        if input.offset != bytes.len() {
            return Err(invalid());
        }
        let graph = Self { forms, nodes };
        graph.validate()?;
        Ok(graph)
    }

    fn validate(&self) -> Result<(), RuntimeError> {
        let valid = |id: Id| usize::try_from(id).is_ok_and(|id| id < self.nodes.len());
        let node = |id: Id| {
            usize::try_from(id)
                .ok()
                .and_then(|index| self.nodes.get(index))
        };
        let integer = |id| matches!(node(id), Some(Node::Fixnum(_) | Node::Bignum { .. }));
        let real = |id| {
            matches!(
                node(id),
                Some(Node::Fixnum(_) | Node::Bignum { .. } | Node::Ratio(..) | Node::Double(_))
            )
        };
        let positive_integer = |id| {
            if let Some(Node::Fixnum(value)) = node(id) {
                *value > 0
            } else if let Some(Node::Bignum { negative, limbs }) = node(id) {
                !negative && limbs.iter().any(|limb| *limb != 0)
            } else {
                false
            }
        };
        if self.forms.iter().copied().any(|id| !valid(id)) {
            return Err(invalid());
        }
        for node in &self.nodes {
            let ok = match node {
                Node::Cons(car, cdr) => valid(*car) && valid(*cdr),
                Node::Ratio(first, second) => integer(*first) && positive_integer(*second),
                Node::Complex(first, second) => real(*first) && real(*second),
                Node::Vector(values) => values.iter().copied().all(valid),
                Node::Pathname(parts) => parts.iter().copied().all(valid),
                Node::Instance {
                    creation,
                    initialization,
                } => valid(*creation) && initialization.is_none_or(valid),
                Node::Nil
                | Node::True
                | Node::Fixnum(_)
                | Node::Character(_)
                | Node::Bignum { .. }
                | Node::Double(_)
                | Node::Symbol { .. }
                | Node::String(_)
                | Node::Package(_) => true,
            };
            if !ok {
                return Err(invalid());
            }
        }
        self.validate_creation_dependencies()?;
        Ok(())
    }

    fn validate_creation_dependencies(&self) -> Result<(), RuntimeError> {
        let mut incoming = vec![0_usize; self.nodes.len()];
        let mut successors = vec![Vec::new(); self.nodes.len()];
        let mut instances = 0_usize;
        for (owner, node) in self.nodes.iter().enumerate() {
            let Node::Instance { creation, .. } = node else {
                continue;
            };
            instances += 1;
            let mut seen = vec![false; self.nodes.len()];
            let mut pending = vec![*creation];
            while let Some(id) = pending.pop() {
                let index = usize::try_from(id).map_err(|_| invalid())?;
                let visited = seen.get_mut(index).ok_or_else(invalid)?;
                if *visited {
                    continue;
                }
                *visited = true;
                match self.nodes.get(index).ok_or_else(invalid)? {
                    Node::Instance { .. } => {
                        *incoming.get_mut(owner).ok_or_else(invalid)? += 1;
                        successors.get_mut(index).ok_or_else(invalid)?.push(owner);
                    }
                    Node::Cons(first, second)
                    | Node::Ratio(first, second)
                    | Node::Complex(first, second) => pending.extend([*first, *second]),
                    Node::Vector(parts) => pending.extend(parts),
                    Node::Pathname(parts) => pending.extend(parts),
                    Node::Nil
                    | Node::True
                    | Node::Fixnum(_)
                    | Node::Character(_)
                    | Node::Bignum { .. }
                    | Node::Double(_)
                    | Node::Symbol { .. }
                    | Node::String(_)
                    | Node::Package(_) => {}
                }
            }
        }
        let mut pending = self
            .nodes
            .iter()
            .zip(&incoming)
            .enumerate()
            .filter_map(|(index, (node, count))| {
                (matches!(node, Node::Instance { .. }) && *count == 0).then_some(index)
            })
            .collect::<Vec<_>>();
        let mut processed = 0_usize;
        while let Some(index) = pending.pop() {
            processed += 1;
            for successor in successors.get(index).ok_or_else(invalid)? {
                let count = incoming.get_mut(*successor).ok_or_else(invalid)?;
                *count = count.checked_sub(1).ok_or_else(invalid)?;
                if *count == 0 {
                    pending.push(*successor);
                }
            }
        }
        if processed != instances {
            return Err(invalid());
        }
        Ok(())
    }
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_len(out: &mut Vec<u8>, value: usize) -> Result<(), RuntimeError> {
    write_u32(out, u32::try_from(value).map_err(|_| invalid())?);
    Ok(())
}

fn write_string(out: &mut Vec<u8>, value: &str) -> Result<(), RuntimeError> {
    write_len(out, value.len())?;
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

struct Input<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Input<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], RuntimeError> {
        let end = self.offset.checked_add(count).ok_or_else(invalid)?;
        let bytes = self.bytes.get(self.offset..end).ok_or_else(invalid)?;
        self.offset = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], RuntimeError> {
        self.take(N)?.try_into().map_err(|_| invalid())
    }

    fn byte(&mut self) -> Result<u8, RuntimeError> {
        self.array::<1>()?.first().copied().ok_or_else(invalid)
    }

    fn u32(&mut self) -> Result<u32, RuntimeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn count(&mut self, item_size: usize) -> Result<usize, RuntimeError> {
        let count = usize::try_from(self.u32()?).map_err(|_| invalid())?;
        if count > self.bytes.len().saturating_sub(self.offset) / item_size {
            return Err(invalid());
        }
        Ok(count)
    }

    fn string(&mut self) -> Result<String, RuntimeError> {
        let length = self.count(1)?;
        String::from_utf8(self.take(length)?.to_vec()).map_err(|_| invalid())
    }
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
