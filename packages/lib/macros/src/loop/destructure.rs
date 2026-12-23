//! `d-var-spec` binding shared by every clause that takes a variable.

use super::held::Emit;
use super::typed::{type_declaration, typed_placeholder};
use super::{Result, Word, symbol_name};

/// One level of `LET`.
#[derive(Default)]
pub(super) struct Variables {
    pub bindings: Vec<usize>,
    pub declarations: Vec<usize>,
    /// Assignments that run right after the variables are bound.
    pub setup: Vec<usize>,
    /// Every user variable bound so far in this loop, as held indices.
    pub names: Vec<usize>,
}

impl Variables {
    pub fn bind(&mut self, emit: &mut Emit<'_>, variable: usize, value: usize) -> Result<()> {
        let binding = emit.list(&[variable, value])?;
        self.bindings.push(binding);
        Ok(())
    }

    /// Bind the simple variable `variable`, declaring its type and giving it
    /// `initial`, or a value of that type when there is no initial value.
    pub fn declare(
        &mut self,
        emit: &mut Emit<'_>,
        variable: usize,
        type_spec: Option<usize>,
        initial: Option<usize>,
    ) -> Result<()> {
        symbol_name(emit.ctx, emit.get(variable)?)?;
        let initial = match (initial, type_spec) {
            (Some(initial), _) => initial,
            (None, Some(spec)) => typed_placeholder(emit, spec)?,
            (None, None) => emit.nil(),
        };
        if let Some(spec) = type_spec {
            let declaration = type_declaration(emit, spec, variable)?;
            self.declarations.push(declaration);
        }
        self.names.push(variable);
        self.bind(emit, variable, initial)
    }

    /// Bind every variable in `pattern` and return the assignments that
    /// destructure the value of the form `source` into them, left to right.
    pub fn destructure(
        &mut self,
        emit: &mut Emit<'_>,
        pattern: usize,
        type_spec: Option<usize>,
        source: usize,
    ) -> Result<Vec<usize>> {
        let mut assignments = Vec::new();
        self.walk(emit, pattern, type_spec, source, &mut assignments)?;
        Ok(assignments)
    }

    fn walk(
        &mut self,
        emit: &mut Emit<'_>,
        pattern: usize,
        type_spec: Option<usize>,
        source: usize,
        assignments: &mut Vec<usize>,
    ) -> Result<()> {
        let word = emit.get(pattern)?;
        if word == Word::NIL {
            return Ok(());
        }
        if !word.is_cons() {
            self.declare(emit, pattern, type_spec, None)?;
            let assignment = emit.assign(&[(pattern, source)])?;
            assignments.push(assignment);
            return Ok(());
        }
        let first = ncl_object::car(emit.ctx, emit.get(pattern)?)?;
        let first = emit.word(first);
        let rest = ncl_object::cdr(emit.ctx, emit.get(pattern)?)?;
        let rest = emit.word(rest);
        let (first_type, rest_type) = match type_spec {
            Some(spec) if emit.get(spec)?.is_cons() => {
                let first = ncl_object::car(emit.ctx, emit.get(spec)?)?;
                let first = emit.word(first);
                let rest = ncl_object::cdr(emit.ctx, emit.get(spec)?)?;
                (Some(first), Some(emit.word(rest)))
            }
            other => (other, other),
        };
        let first_source = emit.form("CAR", &[source])?;
        self.walk(emit, first, first_type, first_source, assignments)?;
        if emit.get(rest)? == Word::NIL {
            return Ok(());
        }
        let rest_source = emit.form("CDR", &[source])?;
        self.walk(emit, rest, rest_type, rest_source, assignments)
    }
}
