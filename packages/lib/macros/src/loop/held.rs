//! Rooted storage for the words an expansion reads and builds.

use super::{ObjectError, Result, Runtime, ThreadContext, Word, fresh_symbol, symbol};

/// Every word handled during expansion lives in `held` and is referred to by
/// index, so that a collection triggered by any allocation can forward it.
pub(super) struct Emit<'a> {
    pub ctx: &'a mut ThreadContext,
    pub runtime: &'a Runtime,
    pub held: Vec<Word>,
}

/// The shape of a form to build from words that are already held.
pub(super) enum Form<'f> {
    At(usize),
    List(&'f [Self]),
    Call(&'f str, &'f [Self]),
    Set(usize, &'f Self),
}

impl<'a> Emit<'a> {
    /// The held index of the form that `shape` describes.
    pub fn build(&mut self, shape: &Form<'_>) -> Result<usize> {
        match *shape {
            Form::At(index) => Ok(index),
            Form::List(items) => {
                let items = self.build_all(items)?;
                self.list(&items)
            }
            Form::Call(name, arguments) => {
                let arguments = self.build_all(arguments)?;
                self.form(name, &arguments)
            }
            Form::Set(variable, value) => {
                let value = self.build(value)?;
                self.assign(&[(variable, value)])
            }
        }
    }

    fn build_all(&mut self, shapes: &[Form<'_>]) -> Result<Vec<usize>> {
        shapes.iter().map(|shape| self.build(shape)).collect()
    }

    pub const fn new(ctx: &'a mut ThreadContext, runtime: &'a Runtime) -> Self {
        Self {
            ctx,
            runtime,
            held: Vec::new(),
        }
    }

    pub fn word(&mut self, word: Word) -> usize {
        self.held.push(word);
        self.held.len() - 1
    }

    pub fn get(&self, index: usize) -> Result<Word> {
        self.held.get(index).copied().ok_or(ObjectError::TypeError)
    }

    pub fn nil(&mut self) -> usize {
        self.word(Word::NIL)
    }

    pub fn fixnum(&mut self, value: i64) -> usize {
        self.word(Word::fixnum(value))
    }

    pub fn allocating(
        &mut self,
        make: impl FnOnce(&mut ThreadContext, &Runtime, &[Word]) -> Result,
    ) -> Result<usize> {
        let runtime = self.runtime;
        let (value, refreshed) = ncl_object::with_roots(self.ctx, &self.held, |ctx, roots| {
            let current = roots.iter().map(|root| **root).collect::<Vec<_>>();
            let value = make(ctx, runtime, &current)?;
            let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
            Ok((value, refreshed))
        })?;
        self.held = refreshed;
        Ok(self.word(value))
    }

    /// The interned symbol `name`, in `COMMON-LISP` unless it is qualified.
    pub fn sym(&mut self, name: &str) -> Result<usize> {
        self.allocating(|ctx, runtime, _| symbol(ctx, runtime, name))
    }

    pub fn gensym(&mut self) -> Result<usize> {
        self.allocating(|ctx, runtime, _| fresh_symbol(ctx, runtime))
    }

    pub fn list(&mut self, items: &[usize]) -> Result<usize> {
        let mut result = self.nil();
        for &item in items.iter().rev() {
            result = self.cons(item, result)?;
        }
        Ok(result)
    }

    fn cons(&mut self, head: usize, tail: usize) -> Result<usize> {
        let runtime = self.runtime;
        let (value, refreshed) = ncl_object::with_roots(self.ctx, &self.held, |ctx, roots| {
            let pick = |index: usize| {
                roots
                    .get(index)
                    .map(|root| **root)
                    .ok_or(ObjectError::TypeError)
            };
            let value = ncl_object::make_cons(ctx, runtime, pick(head)?, pick(tail)?)?;
            let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
            Ok((value, refreshed))
        })?;
        self.held = refreshed;
        Ok(self.word(value))
    }

    /// `(name arguments...)`.
    pub fn form(&mut self, name: &str, arguments: &[usize]) -> Result<usize> {
        let operator = self.sym(name)?;
        let mut items = Vec::with_capacity(arguments.len() + 1);
        items.push(operator);
        items.extend_from_slice(arguments);
        self.list(&items)
    }

    /// The single form that evaluates `forms` in order.
    pub fn progn(&mut self, forms: &[usize]) -> Result<usize> {
        if let [only] = forms {
            Ok(*only)
        } else {
            self.form("PROGN", forms)
        }
    }

    pub fn quote(&mut self, value: usize) -> Result<usize> {
        self.form("QUOTE", &[value])
    }

    pub fn function(&mut self, value: usize) -> Result<usize> {
        self.form("FUNCTION", &[value])
    }

    /// `(psetq ...)`, or `setq` when only one variable is assigned.
    pub fn assign(&mut self, pairs: &[(usize, usize)]) -> Result<usize> {
        let operator = if pairs.len() == 1 { "SETQ" } else { "PSETQ" };
        let arguments = pairs
            .iter()
            .flat_map(|&pair| <[usize; 2]>::from(pair))
            .collect::<Vec<_>>();
        self.form(operator, &arguments)
    }

    /// `(let ((temporary value)) (build temporary))`, or `(build value)` when
    /// `value` cannot transfer control.
    ///
    /// The compiler emits invalid IR for a control transfer in an argument or
    /// test position, so user forms are bound before they are used there.
    pub fn through_temporary(
        &mut self,
        value: usize,
        build: impl FnOnce(&mut Self, usize) -> Result<usize>,
    ) -> Result<usize> {
        if !self.get(value)?.is_cons() {
            return build(self, value);
        }
        let temporary = self.gensym()?;
        let binding = self.list(&[temporary, value])?;
        let bindings = self.list(&[binding])?;
        let body = build(self, temporary)?;
        self.form("LET", &[bindings, body])
    }
}
