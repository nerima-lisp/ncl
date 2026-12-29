use super::{Restore, State, symbol};
use crate::compile::graph::{Id, Node, capture, invalid};
use crate::{Evaluation, RuntimeError};
use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{HeapRootedWord, HeapRootedWords, Word, make_simple_vector, simple_vector_set};

impl Restore {
    pub(super) fn hash_table(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
        (test, weakness): (HashTest, Weakness),
        [rehash_size, rehash_threshold]: [Id; 2],
    ) -> Result<(), RuntimeError> {
        let test = match test {
            HashTest::Eq => "EQ",
            HashTest::Eql => "EQL",
            HashTest::Equal => "EQUAL",
            HashTest::Equalp => "EQUALP",
        };
        let weakness = match weakness {
            Weakness::None => None,
            Weakness::Key => Some("KEY"),
            Weakness::Value => Some("VALUE"),
            Weakness::KeyAndValue => Some("KEY-AND-VALUE"),
            Weakness::KeyOrValue => Some("KEY-OR-VALUE"),
        };
        let size = self.object(runtime, rehash_size)?;
        let size = HeapRootedWord::new(runtime.context, size)?;
        let threshold = self.object(runtime, rehash_threshold)?;
        let threshold = HeapRootedWord::new(runtime.context, threshold)?;
        let mut args = HeapRootedWords::new(runtime.context, &[])?;
        for (package, name) in [
            ("KEYWORD", "TEST"),
            ("COMMON-LISP", test),
            ("KEYWORD", "WEAKNESS"),
        ] {
            let word = symbol(runtime, package, name)?;
            args.push(runtime.context, word)?;
        }
        let weakness = match weakness {
            Some(name) => symbol(runtime, "KEYWORD", name)?,
            None => Word::NIL,
        };
        args.push(runtime.context, weakness)?;
        let rehash = [("REHASH-SIZE", &size), ("REHASH-THRESHOLD", &threshold)];
        for (name, value) in rehash {
            let word = symbol(runtime, "KEYWORD", name)?;
            args.push(runtime.context, word)?;
            args.push(runtime.context, value.get())?;
        }
        let values = args.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
        let table = capture::call(runtime, "MAKE-HASH-TABLE", &values)?.0;
        self.set(index, table)?;
        self.set_state(index, State::Initializing)
    }

    /// EQUAL and EQUALP hash a key by its contents. A key in the same component
    /// as its table can still be under construction, so it is inserted after the
    /// whole graph exists.
    pub(super) fn hash_entries(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
        test: HashTest,
        entries: Vec<(Id, Id)>,
    ) -> Result<(), RuntimeError> {
        for (key, value) in entries {
            let position = usize::try_from(key).map_err(|_| invalid())?;
            if matches!(test, HashTest::Equal | HashTest::Equalp)
                && self.components.get(position) == self.components.get(index)
            {
                self.pending_hash_entries.push((index, key, value));
            } else {
                self.hash_entry(runtime, index, key, value)?;
            }
        }
        Ok(())
    }

    fn hash_entry(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
        key: Id,
        value: Id,
    ) -> Result<(), RuntimeError> {
        let key = self.object(runtime, key)?;
        let key = HeapRootedWord::new(runtime.context, key)?;
        let value = self.object(runtime, value)?;
        HashTable::from_word(self.get(index)?).insert(
            runtime.context,
            &runtime.access.object,
            key.get(),
            value,
        )?;
        Ok(())
    }

    pub(super) fn finish_hash_entries(
        &mut self,
        runtime: &mut Evaluation<'_>,
    ) -> Result<(), RuntimeError> {
        while let Some((index, key, value)) = self.pending_hash_entries.pop() {
            self.hash_entry(runtime, index, key, value)?;
        }
        Ok(())
    }

    pub(super) fn prepare_displacement(
        &mut self,
        runtime: &mut Evaluation<'_>,
        id: Id,
    ) -> Result<Word, RuntimeError> {
        self.nested(|restore| {
            let index = usize::try_from(id).map_err(|_| invalid())?;
            match restore.state(index)? {
                State::Prepared | State::Initializing | State::Done => return restore.get(index),
                State::Creating => return Err(invalid()),
                State::Created => return restore.object(runtime, id),
                State::Unseen => {}
            }
            let node = restore.graph.nodes.get(index).ok_or_else(invalid)?.clone();
            if let Node::Vector(elements) = &node {
                restore.set_state(index, State::Creating)?;
                let word = make_simple_vector(
                    runtime.context,
                    &runtime.access.object,
                    &vec![Word::NIL; elements.len()],
                )?;
                restore.set(index, word)?;
                restore.set_state(index, State::Prepared)?;
                restore.get(index)
            } else if matches!(node, Node::Array { .. }) {
                restore.set_state(index, State::Creating)?;
                restore.array_shell(runtime, index, node)?;
                restore.get(index)
            } else {
                restore.object(runtime, id)
            }
        })
    }

    pub(super) fn array_shell(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
        node: Node,
    ) -> Result<(), RuntimeError> {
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
        let dimensions = dimensions
            .into_iter()
            .map(|dim| usize::try_from(dim).map_err(|_| invalid()))
            .collect::<Result<Vec<_>, _>>()?;
        let target = if let Some((target, offset)) = displacement {
            Some((
                self.prepare_displacement(runtime, target)?,
                usize::try_from(offset).map_err(|_| invalid())?,
            ))
        } else {
            None
        };
        let word = if simple {
            ncl_object::make_specialized_array(
                runtime.context,
                &runtime.access.object,
                element_type,
                &vec![element_type.default_initial_element(); elements.len()],
            )?
        } else {
            ncl_arrays::make_array(
                runtime.context,
                &runtime.access.object,
                &dimensions,
                ncl_arrays::ArrayOptions {
                    element_type,
                    initial_element: element_type.default_initial_element(),
                    adjustable,
                    fill_pointer: fill_pointer
                        .map(usize::try_from)
                        .transpose()
                        .map_err(|_| invalid())?,
                    displaced_to: target.map(|(word, _)| word),
                    displaced_index_offset: target.map_or(0, |(_, offset)| offset),
                },
            )?
        };
        self.set(index, word)?;
        self.set_state(index, State::Prepared)
    }

    pub(super) fn complete_prepared(
        &mut self,
        runtime: &mut Evaluation<'_>,
        index: usize,
    ) -> Result<(), RuntimeError> {
        let node = self.graph.nodes.get(index).ok_or_else(invalid)?.clone();
        self.set_state(index, State::Initializing)?;
        if let Node::Vector(elements) = node {
            for (position, id) in elements.into_iter().enumerate() {
                let value = self.object(runtime, id)?;
                simple_vector_set(runtime.context, self.get(index)?, position, value)?;
            }
        } else if let Node::Array {
            elements,
            displacement,
            ..
        } = node
        {
            for (position, id) in elements.into_iter().enumerate() {
                let value = self.object(runtime, id)?;
                ncl_arrays::array_row_major_set(
                    runtime.context,
                    self.get(index)?,
                    position,
                    value,
                )?;
            }
            self.set_state(index, State::Done)?;
            if let Some((target, _)) = displacement {
                self.object(runtime, target)?;
            }
        } else {
            return Err(invalid());
        }
        self.set_state(index, State::Done)
    }
}
