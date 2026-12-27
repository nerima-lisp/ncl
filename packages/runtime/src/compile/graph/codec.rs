use super::{Graph, Id, Node, invalid};
use crate::RuntimeError;
use ncl_object::ArrayElementType;
use ncl_object::hash_table::{HashTest, Weakness};

// The byte of a tag in a FASL is its position in one of these tables.
const ELEMENT_TYPES: [ArrayElementType; 10] = [
    ArrayElementType::T,
    ArrayElementType::Bit,
    ArrayElementType::Character,
    ArrayElementType::BaseChar,
    ArrayElementType::Fixnum,
    ArrayElementType::Signed,
    ArrayElementType::Unsigned,
    ArrayElementType::SingleFloat,
    ArrayElementType::DoubleFloat,
    ArrayElementType::Nil,
];
const HASH_TESTS: [HashTest; 4] = [
    HashTest::Eq,
    HashTest::Eql,
    HashTest::Equal,
    HashTest::Equalp,
];
const WEAKNESSES: [Weakness; 5] = [
    Weakness::None,
    Weakness::Key,
    Weakness::Value,
    Weakness::KeyAndValue,
    Weakness::KeyOrValue,
];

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
                    write_symbol(&mut out, package.as_deref(), name)?;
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
                array @ Node::Array { .. } => write_array(&mut out, array)?,
                Node::HashTable {
                    test,
                    weakness,
                    rehash_size,
                    rehash_threshold,
                    entries,
                } => write_hash_table(
                    &mut out,
                    (*test, *weakness),
                    [*rehash_size, *rehash_threshold],
                    entries,
                )?,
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
                15 => input.array_node()?,
                16 => input.hash_table_node()?,
                17..=u8::MAX => return Err(invalid()),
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
}

fn write_hash_table(
    out: &mut Vec<u8>,
    (test, weakness): (HashTest, Weakness),
    [rehash_size, rehash_threshold]: [Id; 2],
    entries: &[(Id, Id)],
) -> Result<(), RuntimeError> {
    out.extend_from_slice(&[16, tag(&HASH_TESTS, &test)?, tag(&WEAKNESSES, &weakness)?]);
    write_u32(out, rehash_size);
    write_u32(out, rehash_threshold);
    write_len(out, entries.len())?;
    for (key, value) in entries {
        write_u32(out, *key);
        write_u32(out, *value);
    }
    Ok(())
}

fn write_array(out: &mut Vec<u8>, node: &Node) -> Result<(), RuntimeError> {
    let Node::Array {
        element_type,
        dimensions,
        adjustable,
        fill_pointer,
        displacement,
        simple,
        elements,
    } = node
    else {
        return Err(invalid());
    };
    out.extend_from_slice(&[
        15,
        tag(&ELEMENT_TYPES, element_type)?,
        u8::from(*adjustable),
        u8::from(*simple),
    ]);
    write_len(out, dimensions.len())?;
    for dimension in dimensions {
        write_u32(out, *dimension);
    }
    out.push(u8::from(fill_pointer.is_some()));
    if let Some(fill) = fill_pointer {
        write_u32(out, *fill);
    }
    out.push(u8::from(displacement.is_some()));
    if let Some((target, offset)) = displacement {
        write_u32(out, *target);
        write_u32(out, *offset);
    }
    write_len(out, elements.len())?;
    for element in elements {
        write_u32(out, *element);
    }
    Ok(())
}

fn write_symbol(out: &mut Vec<u8>, package: Option<&str>, name: &str) -> Result<(), RuntimeError> {
    out.extend_from_slice(&[4, u8::from(package.is_some())]);
    if let Some(package) = package {
        write_string(out, package)?;
    }
    write_string(out, name)
}

fn tag<T: PartialEq>(table: &[T], value: &T) -> Result<u8, RuntimeError> {
    let position = table.iter().position(|entry| entry == value);
    u8::try_from(position.ok_or_else(invalid)?).map_err(|_| invalid())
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

    fn tagged<T: Copy>(&mut self, table: &[T]) -> Result<T, RuntimeError> {
        let position = usize::from(self.byte()?);
        table.get(position).copied().ok_or_else(invalid)
    }

    fn flag(&mut self) -> Result<bool, RuntimeError> {
        self.tagged(&[false, true])
    }

    fn ids(&mut self) -> Result<Vec<u32>, RuntimeError> {
        let count = self.count(4)?;
        let mut ids = Vec::with_capacity(count);
        for _ in 0..count {
            ids.push(self.u32()?);
        }
        Ok(ids)
    }

    fn array_node(&mut self) -> Result<Node, RuntimeError> {
        let element_type = self.tagged(&ELEMENT_TYPES)?;
        let adjustable = self.flag()?;
        let simple = self.flag()?;
        let dimensions = self.ids()?;
        let fill_pointer = if self.flag()? {
            Some(self.u32()?)
        } else {
            None
        };
        let displacement = if self.flag()? {
            Some((self.u32()?, self.u32()?))
        } else {
            None
        };
        Ok(Node::Array {
            element_type,
            dimensions,
            adjustable,
            fill_pointer,
            displacement,
            simple,
            elements: self.ids()?,
        })
    }

    fn hash_table_node(&mut self) -> Result<Node, RuntimeError> {
        let test = self.tagged(&HASH_TESTS)?;
        let weakness = self.tagged(&WEAKNESSES)?;
        let rehash_size = self.u32()?;
        let rehash_threshold = self.u32()?;
        let count = self.count(8)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            entries.push((self.u32()?, self.u32()?));
        }
        Ok(Node::HashTable {
            test,
            weakness,
            rehash_size,
            rehash_threshold,
            entries,
        })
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
