//! Accumulation clauses and the value a LOOP returns.

use super::destructure::Variables;
use super::driver::declare_type;
use super::held::Emit;
use super::typed::typed_numeric_placeholder;
use super::{AccumulatorKind, Result, Word, symbol_name};

/// Kinds that may share one variable.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    List,
    Total,
    Extremum,
}

struct Accumulator {
    /// The `INTO` symbol, or `None` for the value the loop returns.
    into: Option<Word>,
    category: Category,
    variable: usize,
    /// The last cons of a list accumulator.
    tail: usize,
}

#[derive(Default)]
pub(super) struct Accumulators {
    entries: Vec<Accumulator>,
    /// `T` once `ALWAYS`/`NEVER` appears, `NIL` once `THEREIS` does.
    quantified: Option<Word>,
    /// Set when the clauses cannot be combined, a `program-error` in CL.
    pub invalid: bool,
    pub variables: Variables,
}

pub(super) struct Accumulate {
    pub kind: AccumulatorKind,
    pub form: usize,
    pub into: Option<usize>,
    pub type_spec: Option<usize>,
}

impl Accumulators {
    pub fn quantify(&mut self, value: Word) {
        self.invalid |= self
            .entries
            .iter()
            .any(|accumulator| accumulator.into.is_none());
        self.quantified = Some(value);
    }

    /// The held index of the value the loop returns when it runs to its end.
    pub fn result(&self, emit: &mut Emit<'_>) -> usize {
        let value = self.quantified;
        self.entries
            .iter()
            .find(|accumulator| accumulator.into.is_none())
            .map_or_else(
                || emit.word(value.unwrap_or(Word::NIL)),
                |accumulator| accumulator.variable,
            )
    }

    fn target(
        &mut self,
        emit: &mut Emit<'_>,
        category: Category,
        clause: &Accumulate,
    ) -> Result<(usize, usize)> {
        let into = clause.into.map(|into| emit.get(into)).transpose()?;
        // `into` is re-read through its held index, which collections forward.
        for accumulator in &self.entries {
            let same = match (accumulator.into, clause.into) {
                (None, None) => true,
                (Some(_), Some(into)) => emit.get(accumulator.variable)? == emit.get(into)?,
                _ => false,
            };
            if same {
                self.invalid |= accumulator.category != category;
                return Ok((accumulator.variable, accumulator.tail));
            }
        }
        self.invalid |= into.is_none() && self.quantified.is_some();
        let variable = match clause.into {
            Some(into) => {
                symbol_name(emit.ctx, emit.get(into)?)?;
                self.variables.names.push(into);
                into
            }
            None => emit.gensym()?,
        };
        let initial = match (category, clause.type_spec) {
            (Category::Total, Some(spec)) => {
                let initial = typed_numeric_placeholder(emit, spec)?;
                declare_type(emit, &mut self.variables, spec, variable)?;
                initial
            }
            (Category::Total, None) => emit.fixnum(0),
            (Category::List | Category::Extremum, _) => emit.nil(),
        };
        self.variables.bind(emit, variable, initial)?;
        let tail = if category == Category::List {
            let tail = emit.gensym()?;
            let nil = emit.nil();
            self.variables.bind(emit, tail, nil)?;
            tail
        } else {
            variable
        };
        self.entries.push(Accumulator {
            into,
            category,
            variable,
            tail,
        });
        Ok((variable, tail))
    }

    /// Attach the list made by `list` after the current last cons.
    fn splice(emit: &mut Emit<'_>, (head, tail): (usize, usize), list: usize) -> Result<usize> {
        let piece = emit.gensym()?;
        let binding = emit.list(&[piece, list])?;
        let bindings = emit.list(&[binding])?;
        let link = emit.form("RPLACD", &[tail, piece])?;
        let start = emit.assign(&[(head, piece)])?;
        let attach = emit.form("IF", &[tail, link, start])?;
        let consp = emit.form("CONSP", &[piece])?;
        let end = emit.form("LAST", &[piece])?;
        let advance = emit.assign(&[(tail, end)])?;
        let advance = emit.form("WHEN", &[consp, advance])?;
        let when = emit.form("WHEN", &[piece, attach, advance])?;
        emit.form("LET", &[bindings, when])
    }

    pub fn expand(&mut self, emit: &mut Emit<'_>, clause: &Accumulate) -> Result<usize> {
        let category = match clause.kind {
            AccumulatorKind::Collect | AccumulatorKind::Append | AccumulatorKind::Nconc => {
                Category::List
            }
            AccumulatorKind::Count | AccumulatorKind::Sum => Category::Total,
            AccumulatorKind::Maximize | AccumulatorKind::Minimize => Category::Extremum,
        };
        let (variable, tail) = self.target(emit, category, clause)?;
        let kind = clause.kind;
        emit.through_temporary(clause.form, |emit, value| {
            Self::accumulate(emit, kind, (variable, tail), value)
        })
    }

    fn accumulate(
        emit: &mut Emit<'_>,
        kind: AccumulatorKind,
        (variable, tail): (usize, usize),
        value: usize,
    ) -> Result<usize> {
        match kind {
            AccumulatorKind::Collect => {
                let cell = emit.form("LIST", &[value])?;
                let link = emit.form("RPLACD", &[tail, cell])?;
                let link = emit.form("CDR", &[link])?;
                let extend = emit.assign(&[(tail, link)])?;
                let cell = emit.form("LIST", &[value])?;
                let begin = emit.assign(&[(tail, cell)])?;
                let begin = emit.assign(&[(variable, begin)])?;
                emit.form("IF", &[tail, extend, begin])
            }
            AccumulatorKind::Append => {
                let piece = emit.gensym()?;
                let binding = emit.list(&[piece, value])?;
                let bindings = emit.list(&[binding])?;
                let consp = emit.form("CONSP", &[piece])?;
                let copy = emit.form("COPY-LIST", &[piece])?;
                let fresh = emit.form("IF", &[consp, copy, piece])?;
                let splice = Self::splice(emit, (variable, tail), fresh)?;
                emit.form("LET", &[bindings, splice])
            }
            AccumulatorKind::Nconc => Self::splice(emit, (variable, tail), value),
            AccumulatorKind::Count => {
                let one = emit.fixnum(1);
                let next = emit.form("+", &[variable, one])?;
                let increment = emit.assign(&[(variable, next)])?;
                emit.form("WHEN", &[value, increment])
            }
            AccumulatorKind::Sum => {
                let next = emit.form("+", &[variable, value])?;
                emit.assign(&[(variable, next)])
            }
            AccumulatorKind::Maximize | AccumulatorKind::Minimize => {
                let operator = if kind == AccumulatorKind::Maximize {
                    "MAX"
                } else {
                    "MIN"
                };
                let selected = emit.form(operator, &[variable, value])?;
                let select = emit.assign(&[(variable, selected)])?;
                let initialize = emit.assign(&[(variable, value)])?;
                emit.form("IF", &[variable, select, initialize])
            }
        }
    }
}
