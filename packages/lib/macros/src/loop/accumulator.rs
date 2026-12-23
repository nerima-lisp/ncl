//! Accumulation clauses and the value a LOOP returns.

use super::destructure::Variables;
use super::driver::declare_type;
use super::held::{Emit, Form};
use super::typed::typed_numeric_placeholder;
use super::{AccumulatorKind, Result, symbol_name};

/// Kinds that may share one variable.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    List,
    Total,
    Extremum,
}

struct Accumulator {
    /// Whether the loop returns this value, which is so without `INTO`.
    returned: bool,
    category: Category,
    variable: usize,
    /// The last cons of a list accumulator.
    tail: usize,
}

#[derive(Default)]
pub(super) struct Accumulators {
    entries: Vec<Accumulator>,
    /// The truth a quantified loop returns: true once `ALWAYS`/`NEVER`
    /// appears, false once `THEREIS` does.
    quantified: Option<bool>,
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
    pub fn quantify(&mut self, value: bool) {
        self.invalid |= self.entries.iter().any(|accumulator| accumulator.returned);
        self.quantified = Some(value);
    }

    /// The held index of the value the loop returns when it runs to its end.
    pub fn result(&self, emit: &mut Emit<'_>) -> Result<usize> {
        if let Some(accumulator) = self.entries.iter().find(|accumulator| accumulator.returned) {
            return Ok(accumulator.variable);
        }
        if self.quantified == Some(true) {
            emit.sym("T")
        } else {
            Ok(emit.nil())
        }
    }

    fn target(
        &mut self,
        emit: &mut Emit<'_>,
        category: Category,
        clause: &Accumulate,
    ) -> Result<(usize, usize)> {
        for accumulator in &self.entries {
            let same = match clause.into {
                None => accumulator.returned,
                Some(into) => {
                    !accumulator.returned && emit.get(accumulator.variable)? == emit.get(into)?
                }
            };
            if same {
                self.invalid |= accumulator.category != category;
                return Ok((accumulator.variable, accumulator.tail));
            }
        }
        self.invalid |= clause.into.is_none() && self.quantified.is_some();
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
            returned: clause.into.is_none(),
            category,
            variable,
            tail,
        });
        Ok((variable, tail))
    }

    /// Attach the list made by `list` after the current last cons.
    fn splice(emit: &mut Emit<'_>, (head, tail): (usize, usize), list: usize) -> Result<usize> {
        use Form::{At, Call, List, Set};
        let piece = emit.gensym()?;
        emit.build(&Call(
            "LET",
            &[
                List(&[List(&[At(piece), At(list)])]),
                Call(
                    "WHEN",
                    &[
                        At(piece),
                        Call(
                            "IF",
                            &[
                                At(tail),
                                Call("RPLACD", &[At(tail), At(piece)]),
                                Set(head, &At(piece)),
                            ],
                        ),
                        Call(
                            "WHEN",
                            &[
                                Call("CONSP", &[At(piece)]),
                                Set(tail, &Call("LAST", &[At(piece)])),
                            ],
                        ),
                    ],
                ),
            ],
        ))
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
        use Form::{At, Call, List, Set};
        match kind {
            AccumulatorKind::Collect => emit.build(&Call(
                "IF",
                &[
                    At(tail),
                    Set(
                        tail,
                        &Call(
                            "CDR",
                            &[Call("RPLACD", &[At(tail), Call("LIST", &[At(value)])])],
                        ),
                    ),
                    Set(variable, &Set(tail, &Call("LIST", &[At(value)]))),
                ],
            )),
            AccumulatorKind::Append => {
                let piece = emit.gensym()?;
                let fresh = emit.build(&Call(
                    "IF",
                    &[
                        Call("CONSP", &[At(piece)]),
                        Call("COPY-LIST", &[At(piece)]),
                        At(piece),
                    ],
                ))?;
                let splice = Self::splice(emit, (variable, tail), fresh)?;
                emit.build(&Call(
                    "LET",
                    &[List(&[List(&[At(piece), At(value)])]), At(splice)],
                ))
            }
            AccumulatorKind::Nconc => Self::splice(emit, (variable, tail), value),
            AccumulatorKind::Count => {
                let one = emit.fixnum(1);
                emit.build(&Call(
                    "WHEN",
                    &[
                        At(value),
                        Set(variable, &Call("+", &[At(variable), At(one)])),
                    ],
                ))
            }
            AccumulatorKind::Sum => {
                emit.build(&Set(variable, &Call("+", &[At(variable), At(value)])))
            }
            AccumulatorKind::Maximize | AccumulatorKind::Minimize => {
                let operator = if kind == AccumulatorKind::Maximize {
                    "MAX"
                } else {
                    "MIN"
                };
                emit.build(&Call(
                    "IF",
                    &[
                        At(variable),
                        Set(variable, &Call(operator, &[At(variable), At(value)])),
                        Set(variable, &At(value)),
                    ],
                ))
            }
        }
    }
}
