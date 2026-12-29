use super::{Graph, Id, Node, invalid};
use crate::{Evaluation, RuntimeError, RuntimeFunctionCaller};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::typed::FunctionDesignator;
use ncl_object::{
    Bignum, Complex, DoubleFloat, FunctionArguments, FunctionCaller, FunctionObject,
    HeapRootedWord, HeapRootedWords, MultipleValues, ObjectRef, Package, Ratio, Word, bignum_limbs,
    bignum_sign, car, cdr, classify_object, complex_imag, complex_real, double_value,
    ratio_denominator, ratio_numerator, simple_vector_length, simple_vector_ref, string_length,
    string_ref, symbol_name, symbol_package,
};
pub struct Capture {
    forms: Vec<Id>,
    nodes: Vec<Node>,
    roots: Vec<HeapRootedWord>,
    identities: HeapRootedWord,
    depth: usize,
}

impl Capture {
    pub fn new(runtime: &mut Evaluation<'_>) -> Result<Self, RuntimeError> {
        let table = HashTable::new(
            runtime.context,
            &runtime.access.object,
            HashTest::Eq,
            Weakness::None,
        )?;
        Ok(Self {
            forms: Vec::new(),
            nodes: Vec::new(),
            roots: Vec::new(),
            identities: HeapRootedWord::new(runtime.context, table.as_word())?,
            depth: 0,
        })
    }

    pub fn form(&mut self, runtime: &mut Evaluation<'_>, form: Word) -> Result<(), RuntimeError> {
        let id = self.add(runtime, form)?;
        self.forms.push(id);
        Ok(())
    }

    pub fn finish(self) -> Graph {
        Graph {
            forms: self.forms,
            nodes: self.nodes,
        }
    }

    fn add(&mut self, runtime: &mut Evaluation<'_>, word: Word) -> Result<Id, RuntimeError> {
        if self.depth >= 256 {
            return Err(RuntimeError::Native(
                "FASL object graph nesting exceeds 256".to_owned(),
            ));
        }
        self.depth += 1;
        let result = self.add_inner(runtime, word);
        self.depth -= 1;
        result
    }

    fn add_inner(&mut self, runtime: &mut Evaluation<'_>, word: Word) -> Result<Id, RuntimeError> {
        let (index, fresh) = self.reserve(runtime, word)?;
        if !fresh {
            return u32::try_from(index).map_err(|_| invalid());
        }
        let id = u32::try_from(index).map_err(|_| invalid())?;
        let node = if word == Word::NIL {
            Node::Nil
        } else if word == Word::TRUE {
            Node::True
        } else {
            match classify_object(runtime.context, self.root(index)?) {
                ObjectRef::Fixnum(value) => Node::Fixnum(value),
                ObjectRef::Character(value) => {
                    Node::Character(char::from_u32(value).ok_or_else(invalid)?)
                }
                ObjectRef::Bignum(_) => {
                    let value = Bignum::from_word(self.root(index)?);
                    Node::Bignum {
                        negative: bignum_sign(runtime.context, value)?,
                        limbs: bignum_limbs(runtime.context, value)?,
                    }
                }
                ObjectRef::DoubleFloat(_) => {
                    let value = DoubleFloat::from_word(self.root(index)?);
                    Node::Double(double_value(runtime.context, value)?.to_bits())
                }
                ObjectRef::Ratio(_) => {
                    let value = Ratio::from_word(self.root(index)?);
                    let numerator = ratio_numerator(runtime.context, value)?;
                    let numerator = self.add(runtime, numerator)?;
                    let value = Ratio::from_word(self.root(index)?);
                    let denominator = ratio_denominator(runtime.context, value)?;
                    let denominator = self.add(runtime, denominator)?;
                    Node::Ratio(numerator, denominator)
                }
                ObjectRef::Complex(_) => {
                    let value = Complex::from_word(self.root(index)?);
                    let real = complex_real(runtime.context, value)?;
                    let real = self.add(runtime, real)?;
                    let value = Complex::from_word(self.root(index)?);
                    let imaginary = complex_imag(runtime.context, value)?;
                    let imaginary = self.add(runtime, imaginary)?;
                    Node::Complex(real, imaginary)
                }
                ObjectRef::Symbol(_) => {
                    let word = self.root(index)?;
                    let name = text(runtime, symbol_name(runtime.context, word)?)?;
                    let package = symbol_package(runtime.context, word)?;
                    let package = if package == Word::NIL {
                        None
                    } else {
                        Some(text(
                            runtime,
                            Package::from_word(package).name(runtime.context)?,
                        )?)
                    };
                    Node::Symbol { package, name }
                }
                ObjectRef::String(_) => Node::String(text(runtime, self.root(index)?)?),
                ObjectRef::Package(_) => Node::Package(text(
                    runtime,
                    Package::from_word(self.root(index)?).name(runtime.context)?,
                )?),
                ObjectRef::Cons(_) => self.cons(runtime, index)?,
                ObjectRef::SimpleVector(_) => self.vector(runtime, index)?,
                ObjectRef::SpecializedArray(_) | ObjectRef::Array(_) => {
                    self.array(runtime, index)?
                }
                ObjectRef::HashTable(_) => self.hash_table(runtime, index)?,
                ObjectRef::Instance(_) | ObjectRef::Structure(_) => {
                    self.instance(runtime, index)?
                }
                other => {
                    return Err(RuntimeError::Native(format!(
                        "unsupported FASL literal object: {other:?}"
                    )));
                }
            }
        };
        *self.nodes.get_mut(index).ok_or_else(invalid)? = node;
        Ok(id)
    }

    fn root(&self, index: usize) -> Result<Word, RuntimeError> {
        Ok(self.roots.get(index).ok_or_else(invalid)?.get())
    }

    fn reserve(
        &mut self,
        runtime: &mut Evaluation<'_>,
        word: Word,
    ) -> Result<(usize, bool), RuntimeError> {
        let word = HeapRootedWord::new(runtime.context, word)?;
        let table = HashTable::from_word(self.identities.get());
        if let Some(index) = table.get(runtime.context, word.get())? {
            let index = index.as_fixnum().ok_or_else(invalid)?;
            return Ok((usize::try_from(index).map_err(|_| invalid())?, false));
        }
        let index = self.nodes.len();
        u32::try_from(index).map_err(|_| invalid())?;
        self.roots
            .push(HeapRootedWord::new(runtime.context, word.get())?);
        self.nodes.push(Node::Nil);
        HashTable::from_word(self.identities.get()).insert(
            runtime.context,
            &runtime.access.object,
            word.get(),
            Word::fixnum(i64::try_from(index).map_err(|_| invalid())?),
        )?;
        Ok((index, true))
    }

    fn cons(&mut self, runtime: &mut Evaluation<'_>, start: usize) -> Result<Node, RuntimeError> {
        let mut current = start;
        loop {
            let first = car(runtime.context, self.root(current)?)?;
            let first = self.add(runtime, first)?;
            let rest = cdr(runtime.context, self.root(current)?)?;
            let next = if matches!(classify_object(runtime.context, rest), ObjectRef::Cons(_)) {
                let (index, fresh) = self.reserve(runtime, rest)?;
                Some((index, fresh))
            } else {
                None
            };
            if let Some((index, fresh)) = next {
                let id = u32::try_from(index).map_err(|_| invalid())?;
                *self.nodes.get_mut(current).ok_or_else(invalid)? = Node::Cons(first, id);
                if fresh {
                    current = index;
                    continue;
                }
            } else {
                let rest = self.add(runtime, rest)?;
                *self.nodes.get_mut(current).ok_or_else(invalid)? = Node::Cons(first, rest);
            }
            return self.nodes.get(start).cloned().ok_or_else(invalid);
        }
    }

    fn vector(&mut self, runtime: &mut Evaluation<'_>, index: usize) -> Result<Node, RuntimeError> {
        let package = runtime
            .access
            .object
            .find_package(runtime.context, "COMMON-LISP")
            .ok_or_else(invalid)?;
        let class = Package::from_word(package)
            .intern(runtime.context, &runtime.access.object, "CLASS")?
            .0;
        let class = HeapRootedWord::new(runtime.context, class)?;
        if call(runtime, "TYPEP", &[self.root(index)?, class.get()])?.0 != Word::NIL {
            return self.instance(runtime, index);
        }
        let length = simple_vector_length(runtime.context, self.root(index)?)?;
        let mut elements = Vec::with_capacity(length);
        for position in 0..length {
            let value = simple_vector_ref(runtime.context, self.root(index)?, position)?;
            elements.push(self.add(runtime, value)?);
        }
        Ok(Node::Vector(elements))
    }

    fn array(&mut self, runtime: &mut Evaluation<'_>, index: usize) -> Result<Node, RuntimeError> {
        let word = self.root(index)?;
        let simple = matches!(
            classify_object(runtime.context, word),
            ObjectRef::SpecializedArray(_)
        );
        let dimensions = ncl_arrays::array_dimensions(runtime.context, word)?;
        let element_type = ncl_arrays::array_element_type(runtime.context, word)?;
        let adjustable = !simple && ncl_arrays::adjustable_array_p(runtime.context, word)?;
        let fill_pointer =
            if !simple && ncl_arrays::array_has_fill_pointer_p(runtime.context, word)? {
                Some(
                    u32::try_from(ncl_arrays::fill_pointer(runtime.context, word)?)
                        .map_err(|_| invalid())?,
                )
            } else {
                None
            };
        let (target, offset) = ncl_arrays::array_displacement(runtime.context, word)?;
        let displacement = if target == Word::NIL {
            None
        } else {
            Some((
                self.add(runtime, target)?,
                u32::try_from(offset).map_err(|_| invalid())?,
            ))
        };
        let total = dimensions
            .iter()
            .try_fold(1_usize, |n, dim| n.checked_mul(*dim))
            .ok_or_else(invalid)?;
        let mut elements = Vec::with_capacity(total);
        for position in 0..total {
            let word = self.root(index)?;
            let value = ncl_arrays::array_row_major_ref(runtime.context, word, position)?;
            elements.push(self.add(runtime, value)?);
        }
        let dimensions = dimensions
            .into_iter()
            .map(|dim| u32::try_from(dim).map_err(|_| invalid()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Node::Array {
            element_type,
            dimensions,
            adjustable,
            fill_pointer,
            displacement,
            simple,
            elements,
        })
    }

    fn hash_table(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
    ) -> Result<Node, RuntimeError> {
        let table = HashTable::from_word(self.root(index)?);
        let test = table.test(runtime.context)?;
        let weakness = table.weakness(runtime.context)?;
        let mut words = vec![
            table.rehash_size(runtime.context)?,
            table.rehash_threshold(runtime.context)?,
        ];
        table.for_each_entry(runtime.context, |key, value| words.extend([key, value]))?;
        let words = HeapRootedWords::new(runtime.context, &words)?;
        let rehash_size = self.add(runtime, words.get(0).ok_or_else(invalid)?.get())?;
        let rehash_threshold = self.add(runtime, words.get(1).ok_or_else(invalid)?.get())?;
        let mut entries = Vec::with_capacity(words.len().saturating_sub(2) / 2);
        let (pairs, _) = words
            .as_slice()
            .get(2..)
            .ok_or_else(invalid)?
            .as_chunks::<2>();
        for pair in pairs {
            let [key, value] = pair;
            let key = self.add(runtime, key.get())?;
            let value = self.add(runtime, value.get())?;
            entries.push((key, value));
        }
        Ok(Node::HashTable {
            test,
            weakness,
            rehash_size,
            rehash_threshold,
            entries,
        })
    }

    fn instance(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
    ) -> Result<Node, RuntimeError> {
        let pathname = call(runtime, "PATHNAMEP", &[self.root(index)?])?.0;
        if pathname == Word::NIL {
            let (creation, values) = call(runtime, "MAKE-LOAD-FORM", &[self.root(index)?])?;
            let initialization = values
                .as_slice()
                .get(1)
                .copied()
                .filter(|value| *value != Word::NIL);
            let creation = HeapRootedWord::new(runtime.context, creation)?;
            let initialization = initialization
                .map(|value| HeapRootedWord::new(runtime.context, value))
                .transpose()?;
            let creation = self.add(runtime, creation.get())?;
            let initialization = initialization
                .map(|value| self.add(runtime, value.get()))
                .transpose()?;
            Ok(Node::Instance {
                creation,
                initialization,
            })
        } else {
            let mut parts = [0; 6];
            for (position, (part, name)) in parts
                .iter_mut()
                .zip([
                    "PATHNAME-HOST",
                    "PATHNAME-DEVICE",
                    "PATHNAME-DIRECTORY",
                    "PATHNAME-NAME",
                    "PATHNAME-TYPE",
                    "PATHNAME-VERSION",
                ])
                .enumerate()
            {
                let value = call(runtime, name, &[self.root(index)?])?.0;
                if position == 0 && value != Word::NIL {
                    return Err(RuntimeError::Native(
                        "unsupported logical pathname literal".to_owned(),
                    ));
                }
                *part = self.add(runtime, value)?;
            }
            Ok(Node::Pathname(parts))
        }
    }
}

fn text(runtime: &Evaluation<'_>, word: Word) -> Result<String, RuntimeError> {
    let length = string_length(runtime.context, word)?;
    (0..length)
        .map(|index| string_ref(runtime.context, word, index).map_err(RuntimeError::from))
        .collect()
}

pub(super) fn call(
    runtime: &mut Evaluation<'_>,
    name: &str,
    arguments: &[Word],
) -> Result<(Word, MultipleValues), RuntimeError> {
    let roots = HeapRootedWords::new(runtime.context, arguments)?;
    let function = runtime
        .access
        .object
        .function(runtime.context, "COMMON-LISP", name)
        .ok_or_else(invalid)?;
    let function = FunctionObject::try_from(function)?;
    let arguments = roots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let mut values = MultipleValues::new();
    let first = RuntimeFunctionCaller.call_function(
        runtime.context,
        &runtime.access.object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&arguments),
        &mut values,
    )?;
    Ok((first, values))
}
