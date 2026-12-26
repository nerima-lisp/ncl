use super::{Graph, Id, Node, invalid};
use crate::{Runtime, RuntimeError};
use ncl_object::{
    HeapRootedWord, HeapRootedWords, Package, Word, make_bignum_from_limbs, make_complex,
    make_cons, make_double, make_ratio, make_simple_vector, make_string, make_symbol, rplaca,
    rplacd, simple_vector_set,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum State {
    Unseen,
    Creating,
    Created,
    Initializing,
    Done,
}

pub struct Restore {
    graph: Graph,
    roots: HeapRootedWords,
    states: Vec<State>,
    flushing: bool,
    depth: usize,
}

impl Restore {
    pub fn new(runtime: &Runtime, graph: Graph) -> Result<Self, RuntimeError> {
        let count = graph.nodes.len();
        let roots = HeapRootedWords::new(&runtime.context, &vec![Word::NIL; count])?;
        Ok(Self {
            graph,
            roots,
            states: vec![State::Unseen; count],
            flushing: false,
            depth: 0,
        })
    }

    pub fn forms(&self) -> &[Id] {
        &self.graph.forms
    }

    pub fn form(&mut self, runtime: &mut Runtime, id: Id) -> Result<Word, RuntimeError> {
        self.object(runtime, id)?;
        self.flush(runtime)?;
        if self.states.contains(&State::Created) {
            return Err(invalid());
        }
        let index = usize::try_from(id).map_err(|_| invalid())?;
        self.get(index)
    }

    fn object(&mut self, runtime: &mut Runtime, id: Id) -> Result<Word, RuntimeError> {
        if self.depth >= 256 {
            return Err(invalid());
        }
        self.depth += 1;
        let result = self.object_inner(runtime, id);
        self.depth -= 1;
        result
    }

    fn object_inner(&mut self, runtime: &mut Runtime, id: Id) -> Result<Word, RuntimeError> {
        let index = usize::try_from(id).map_err(|_| invalid())?;
        let state = *self.states.get(index).ok_or_else(invalid)?;
        let root = self.roots.get(index).ok_or_else(invalid)?;
        match state {
            State::Done | State::Initializing => return Ok(root.get()),
            State::Created => {
                self.initialize(runtime, index)?;
                return self.get(index);
            }
            State::Creating => return Err(invalid()),
            State::Unseen => {}
        }
        self.set_state(index, State::Creating)?;
        let node = self.graph.nodes.get(index).ok_or_else(invalid)?.clone();
        self.materialize(runtime, index, node)
    }

    fn materialize(
        &mut self,
        runtime: &mut Runtime,
        index: usize,
        node: Node,
    ) -> Result<Word, RuntimeError> {
        match node {
            Node::Nil => self.set(index, Word::NIL)?,
            Node::True => self.set(index, Word::TRUE)?,
            Node::Fixnum(value) => {
                let word = Word::fixnum(value);
                if word.as_fixnum() != Some(value) {
                    return Err(invalid());
                }
                self.set(index, word)?;
            }
            Node::Character(value) => self.set(index, Word::character(u32::from(value)))?,
            Node::Bignum { negative, limbs } => {
                let value = make_bignum_from_limbs(
                    &mut runtime.context,
                    &runtime.object,
                    negative,
                    &limbs,
                )?;
                self.set(index, value.into())?;
            }
            Node::Double(bits) => {
                let value =
                    make_double(&mut runtime.context, &runtime.object, f64::from_bits(bits))?;
                self.set(index, value.into())?;
            }
            Node::Ratio(numerator, denominator) | Node::Complex(numerator, denominator) => {
                self.number_pair(runtime, index, numerator, denominator)?;
            }
            Node::Symbol { package, name } => {
                let symbol = if let Some(package) = package {
                    let package = runtime
                        .object
                        .find_package(&runtime.context, &package)
                        .ok_or_else(invalid)?;
                    Package::from_word(package)
                        .intern(&mut runtime.context, &runtime.object, &name)?
                        .0
                } else {
                    let name = make_string(
                        &mut runtime.context,
                        &runtime.object,
                        &name.chars().collect::<Vec<_>>(),
                    )?;
                    make_symbol(&mut runtime.context, &runtime.object, name)?
                };
                self.set(index, symbol)?;
            }
            Node::String(text) => {
                let word = make_string(
                    &mut runtime.context,
                    &runtime.object,
                    &text.chars().collect::<Vec<_>>(),
                )?;
                self.set(index, word)?;
            }
            Node::Package(name) => {
                let package = runtime
                    .object
                    .find_package(&runtime.context, &name)
                    .ok_or_else(invalid)?;
                self.set(index, package)?;
            }
            Node::Cons(car, cdr) => self.cons(runtime, index, car, cdr)?,
            Node::Vector(elements) => {
                let word = make_simple_vector(
                    &mut runtime.context,
                    &runtime.object,
                    &vec![Word::NIL; elements.len()],
                )?;
                self.set(index, word)?;
                self.set_state(index, State::Initializing)?;
                for (position, id) in elements.into_iter().enumerate() {
                    let value = self.object(runtime, id)?;
                    simple_vector_set(&mut runtime.context, self.get(index)?, position, value)?;
                }
            }
            Node::Pathname(parts) => self.pathname(runtime, index, parts)?,
            Node::Instance { creation, .. } => {
                let creation = self.object(runtime, creation)?;
                let created = runtime.eval_form(creation)?;
                self.set(index, created)?;
                self.set_state(index, State::Created)?;
                self.initialize(runtime, index)?;
                self.flush(runtime)?;
                return self.get(index);
            }
        }
        self.set_state(index, State::Done)?;
        self.get(index)
    }

    fn number_pair(
        &mut self,
        runtime: &mut Runtime,
        index: usize,
        first: Id,
        second: Id,
    ) -> Result<(), RuntimeError> {
        let first = self.object(runtime, first)?;
        let first = HeapRootedWord::new(&runtime.context, first)?;
        let second = self.object(runtime, second)?;
        let value: Word = if matches!(self.graph.nodes.get(index), Some(Node::Ratio(..))) {
            make_ratio(&mut runtime.context, &runtime.object, first.get(), second)?.into()
        } else {
            make_complex(&mut runtime.context, &runtime.object, first.get(), second)?.into()
        };
        self.set(index, value)
    }

    fn cons(
        &mut self,
        runtime: &mut Runtime,
        index: usize,
        car: Id,
        cdr: Id,
    ) -> Result<(), RuntimeError> {
        let mut current = index;
        let mut pair = (car, cdr);
        let mut visited = Vec::new();
        let word = make_cons(&mut runtime.context, &runtime.object, Word::NIL, Word::NIL)?;
        self.set(current, word)?;
        self.set_state(current, State::Initializing)?;
        loop {
            visited.push(current);
            let car = self.object(runtime, pair.0)?;
            rplaca(&mut runtime.context, self.get(current)?, car)?;
            let next = usize::try_from(pair.1).map_err(|_| invalid())?;
            let next_pair = if let (State::Unseen, Node::Cons(car, cdr)) = (
                self.state(next)?,
                self.graph.nodes.get(next).ok_or_else(invalid)?,
            ) {
                Some((*car, *cdr))
            } else {
                None
            };
            if let Some(next_pair) = next_pair {
                self.set_state(next, State::Creating)?;
                let word = make_cons(&mut runtime.context, &runtime.object, Word::NIL, Word::NIL)?;
                self.set(next, word)?;
                self.set_state(next, State::Initializing)?;
                rplacd(&mut runtime.context, self.get(current)?, self.get(next)?)?;
                current = next;
                pair = next_pair;
                continue;
            }
            let cdr = self.object(runtime, pair.1)?;
            rplacd(&mut runtime.context, self.get(current)?, cdr)?;
            for index in visited.into_iter().rev() {
                self.set_state(index, State::Done)?;
            }
            return Ok(());
        }
    }

    fn pathname(
        &mut self,
        runtime: &mut Runtime,
        index: usize,
        parts: [Id; 6],
    ) -> Result<(), RuntimeError> {
        let args = HeapRootedWords::new(&runtime.context, &[Word::NIL; 12])?;
        for (position, (id, keyword)) in parts
            .into_iter()
            .zip(["HOST", "DEVICE", "DIRECTORY", "NAME", "TYPE", "VERSION"])
            .enumerate()
        {
            let value = self.object(runtime, id)?;
            args.get(position * 2 + 1).ok_or_else(invalid)?.set(value);
            let package = runtime
                .object
                .find_package(&runtime.context, "KEYWORD")
                .ok_or_else(invalid)?;
            let symbol = Package::from_word(package)
                .intern(&mut runtime.context, &runtime.object, keyword)?
                .0;
            args.get(position * 2).ok_or_else(invalid)?.set(symbol);
        }
        let words = args.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
        let word = super::capture::call(runtime, "MAKE-PATHNAME", &words)?.0;
        self.set(index, word)
    }

    fn initialize(&mut self, runtime: &mut Runtime, index: usize) -> Result<(), RuntimeError> {
        if self.state(index)? != State::Created {
            return Ok(());
        }
        let Some(Node::Instance { initialization, .. }) = self.graph.nodes.get(index) else {
            return Err(invalid());
        };
        let initialization = *initialization;
        if let Some(initialization) = initialization {
            let mut seen = vec![false; self.states.len()];
            if self.blocked(initialization, &mut seen)? {
                return Ok(());
            }
            self.set_state(index, State::Initializing)?;
            let form = self.object(runtime, initialization)?;
            runtime.eval_form(form)?;
        }
        self.set_state(index, State::Done)?;
        Ok(())
    }

    fn blocked(&self, id: Id, seen: &mut [bool]) -> Result<bool, RuntimeError> {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            let index = usize::try_from(id).map_err(|_| invalid())?;
            let visited = seen.get_mut(index).ok_or_else(invalid)?;
            if *visited {
                continue;
            }
            *visited = true;
            match self.graph.nodes.get(index).ok_or_else(invalid)? {
                Node::Instance {
                    creation,
                    initialization,
                } => match self.state(index)? {
                    State::Creating => return Ok(true),
                    State::Unseen => {
                        pending.push(*creation);
                        pending.extend(initialization);
                    }
                    State::Created => pending.extend(initialization),
                    State::Initializing | State::Done => {}
                },
                Node::Cons(car, cdr) | Node::Ratio(car, cdr) | Node::Complex(car, cdr) => {
                    pending.extend([*car, *cdr]);
                }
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
        Ok(false)
    }

    fn flush(&mut self, runtime: &mut Runtime) -> Result<(), RuntimeError> {
        if self.flushing {
            return Ok(());
        }
        self.flushing = true;
        let result = (|| {
            loop {
                let before = self
                    .states
                    .iter()
                    .filter(|state| **state == State::Done)
                    .count();
                for index in 0..self.states.len() {
                    if self.state(index)? == State::Created {
                        self.initialize(runtime, index)?;
                    }
                }
                let after = self
                    .states
                    .iter()
                    .filter(|state| **state == State::Done)
                    .count();
                if after == before {
                    return Ok(());
                }
            }
        })();
        self.flushing = false;
        result
    }

    fn set(&self, index: usize, value: Word) -> Result<(), RuntimeError> {
        self.roots.get(index).ok_or_else(invalid)?.set(value);
        Ok(())
    }

    fn get(&self, index: usize) -> Result<Word, RuntimeError> {
        Ok(self.roots.get(index).ok_or_else(invalid)?.get())
    }

    fn state(&self, index: usize) -> Result<State, RuntimeError> {
        self.states.get(index).copied().ok_or_else(invalid)
    }

    fn set_state(&mut self, index: usize, state: State) -> Result<(), RuntimeError> {
        *self.states.get_mut(index).ok_or_else(invalid)? = state;
        Ok(())
    }
}
