use super::Heap;
use crate::heap_state::State;
use crate::{RootToken, Word};
use core::cell::Cell;

/// Failure to remove a heap root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeapRootError {
    /// The token does not identify an active root in this heap.
    InvalidToken,
}

fn trim_root_tombstones(state: &mut State) {
    let State {
        roots,
        root_generations,
        ..
    } = state;
    while roots.last().is_some_and(|root| root.is_null()) {
        let _ = roots.pop();
        let _ = root_generations.pop();
    }
}

fn remove_root(state: &mut State, namespace: u64, token: RootToken) -> bool {
    if token.count != 1 || token.generation == 0 || token.heap_id != namespace {
        return false;
    }
    let Some(generation) = state.root_generations.get_mut(token.index) else {
        return false;
    };
    if *generation != token.generation {
        return false;
    }
    let Some(root) = state.roots.get_mut(token.index) else {
        return false;
    };
    if root.is_null() {
        return false;
    }
    *root = std::ptr::null_mut();
    *generation = 0;
    true
}

fn insert_root(state: &mut State, namespace: u64, value: *mut Word) -> RootToken {
    let generation = state.next_root_generation;
    state.next_root_generation = generation.wrapping_add(1);
    if state.next_root_generation == 0 {
        state.next_root_generation = 1;
    }
    let token = RootToken {
        index: state.roots.len(),
        count: 1,
        generation,
        heap_id: namespace,
    };
    state.roots.push(value);
    state.root_generations.push(generation);
    token
}

impl Heap {
    /// Register a heap-owned precise root slot.
    ///
    /// The referenced slot must outlive the returned token and remain at the
    /// same address until [`Heap::pop_root`] or [`Heap::unregister_root`] is
    /// called.
    pub fn push_root(&self, value: &mut Word) -> RootToken {
        self.register_root(std::ptr::from_mut(value))
    }

    /// Register a heap root backed by interior-mutable storage.
    ///
    /// The cell must outlive the returned token and remain at the same address
    /// until [`Heap::pop_root`] or [`Heap::unregister_root`] is called.
    pub fn push_root_cell(&self, value: &Cell<Word>) -> RootToken {
        self.register_root(value.as_ptr())
    }

    /// Register precise root slots together under one heap lock.
    ///
    /// Every slot must remain at the same address until its token is removed.
    pub fn push_roots(&self, values: &mut [Word]) -> Vec<RootToken> {
        let mut tokens = Vec::with_capacity(values.len());
        if values.is_empty() {
            return tokens;
        }
        let mut state = self.lock_state();
        for value in values {
            tokens.push(insert_root(
                &mut state,
                self.root_namespace,
                std::ptr::from_mut(value),
            ));
        }
        tokens
    }

    fn register_root(&self, value: *mut Word) -> RootToken {
        let mut state = self.lock_state();
        insert_root(&mut state, self.root_namespace, value)
    }

    /// Remove the most recently registered heap-owned root.
    pub fn pop_root(&self, token: RootToken) -> bool {
        let mut state = self.lock_state();
        let Some(end) = token.index.checked_add(token.count) else {
            return false;
        };
        if end != state.roots.len() {
            return false;
        }
        if token.count != 1 || token.generation == 0 || token.heap_id != self.root_namespace {
            return false;
        }
        let Some(root_span) = state.roots.get(token.index..end) else {
            return false;
        };
        if root_span.iter().any(|root| root.is_null())
            || state.root_generations.get(token.index) != Some(&token.generation)
        {
            return false;
        }
        state.roots.truncate(token.index);
        state.root_generations.truncate(token.index);
        trim_root_tombstones(&mut state);
        drop(state);
        true
    }

    /// Remove a heap root by its token, regardless of insertion order.
    ///
    /// This is for owners that cannot wait for newer roots to be removed.
    ///
    /// # Errors
    /// Returns [`HeapRootError::InvalidToken`] when the token is not active in
    /// this heap.
    pub fn unregister_root(&self, token: RootToken) -> Result<(), HeapRootError> {
        self.unregister_roots(std::slice::from_ref(&token))
    }

    /// Remove all given heap roots in reverse order, including after an invalid token.
    ///
    /// # Errors
    /// Returns [`HeapRootError::InvalidToken`] if any token is not active in this heap.
    pub fn unregister_roots(&self, tokens: &[RootToken]) -> Result<(), HeapRootError> {
        if tokens.is_empty() {
            return Ok(());
        }
        let mut state = self.lock_state();
        let mut valid = true;
        for token in tokens.iter().rev().copied() {
            valid &= remove_root(&mut state, self.root_namespace, token);
        }
        trim_root_tombstones(&mut state);
        if valid {
            Ok(())
        } else {
            Err(HeapRootError::InvalidToken)
        }
    }
}
