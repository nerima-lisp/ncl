//! Assemble the clauses, in the order written, into one tagbody.

use super::accumulator::{Accumulate, Accumulators};
use super::clause::{HeldLoopClause, WithVariable};
use super::destructure::Variables;
use super::driver::{Loop, driver, emit_group, repeat};
use super::held::Emit;
use super::holding::hold_clauses;
use super::{
    ConditionalKind, LoopAst, ObjectError, Result, Runtime, ThreadContext, Word, string_length,
    string_ref, symbol_name,
};

/// One level of `LET`: its variables, then the assignments that destructure
/// their initial values, then everything inside.
#[derive(Default)]
struct Scope {
    variables: Variables,
    setup: Vec<usize>,
}

struct Expander<'a, 'b> {
    emit: &'a mut Emit<'b>,
    name: usize,
    state: Loop,
    scopes: Vec<Scope>,
    accumulators: Accumulators,
    /// Whether nothing has run in the loop body yet, apart from `FOR =`
    /// clauses that were assigned at binding time.
    leading: bool,
    body: Vec<usize>,
    initially: Vec<usize>,
    finally: Vec<usize>,
}

fn is_named(emit: &Emit<'_>, word: Word, expected: &str) -> bool {
    let Ok(name) = symbol_name(emit.ctx, word) else {
        return false;
    };
    string_length(emit.ctx, name).is_ok_and(|length| {
        length == expected.len()
            && expected.chars().enumerate().all(|(index, expected)| {
                string_ref(emit.ctx, name, index)
                    .is_ok_and(|actual| actual.eq_ignore_ascii_case(&expected))
            })
    })
}

impl Expander<'_, '_> {
    fn return_from(&mut self, value: usize) -> Result<usize> {
        self.emit.form("RETURN-FROM", &[self.name, value])
    }

    /// A `do`, `return`, accumulation, or conditional clause. `it` is the held
    /// test value when this clause is the first of a conditional branch.
    fn selectable(
        &mut self,
        clause: &HeldLoopClause,
        it: Option<usize>,
        body: &mut Vec<usize>,
    ) -> Result<()> {
        let substitute = |this: &Self, form: usize| -> Result<usize> {
            Ok(match it {
                Some(it) if is_named(this.emit, this.emit.get(form)?, "IT") => it,
                Some(_) | None => form,
            })
        };
        match *clause {
            HeldLoopClause::Do(ref forms) => body.extend(forms.iter().copied()),
            HeldLoopClause::Return(value) => {
                let value = substitute(self, value)?;
                body.push(self.return_from(value)?);
            }
            HeldLoopClause::Accumulate {
                kind,
                form,
                variable,
                type_spec,
            } => {
                let form = substitute(self, form)?;
                let clause = Accumulate {
                    kind,
                    form,
                    into: variable,
                    type_spec,
                };
                body.push(self.accumulators.expand(self.emit, &clause)?);
            }
            HeldLoopClause::Conditional {
                kind,
                test,
                ref then,
                ref otherwise,
            } => body.push(self.conditional(kind, test, then, otherwise)?),
            // check-added-lines: allow(wildcard) only selectable clauses reach here.
            _ => return Err(ObjectError::TypeError),
        }
        Ok(())
    }

    fn branch(&mut self, clauses: &[HeldLoopClause], it: usize) -> Result<usize> {
        let mut body = Vec::new();
        for (position, clause) in clauses.iter().enumerate() {
            self.selectable(clause, (position == 0).then_some(it), &mut body)?;
        }
        if body.is_empty() {
            Ok(self.emit.nil())
        } else {
            self.emit.progn(&body)
        }
    }

    fn conditional(
        &mut self,
        kind: ConditionalKind,
        test: usize,
        then: &[HeldLoopClause],
        otherwise: &[HeldLoopClause],
    ) -> Result<usize> {
        let it = self.emit.gensym()?;
        let mut then = self.branch(then, it)?;
        let mut otherwise = self.branch(otherwise, it)?;
        if kind == ConditionalKind::Unless {
            std::mem::swap(&mut then, &mut otherwise);
        }
        let choose = self.emit.form("IF", &[it, then, otherwise])?;
        let binding = self.emit.list(&[it, test])?;
        let bindings = self.emit.list(&[binding])?;
        self.emit.form("LET", &[bindings, choose])
    }

    /// `WITH` clauses joined by `AND` share one scope.
    fn with(&mut self, clauses: &[HeldLoopClause]) -> Result<()> {
        let mut scope = Scope::default();
        for clause in clauses {
            let HeldLoopClause::With {
                variable,
                type_spec,
                has_init,
                init,
            } = *clause
            else {
                return Err(ObjectError::TypeError);
            };
            let initial = has_init.then_some(init);
            match variable {
                WithVariable::Simple(variable) => {
                    scope
                        .variables
                        .declare(self.emit, variable, type_spec, initial)?;
                }
                WithVariable::Pattern(pattern) => {
                    let value = self.emit.gensym()?;
                    let initial = match initial {
                        Some(initial) => initial,
                        None => self.emit.nil(),
                    };
                    scope.variables.bind(self.emit, value, initial)?;
                    let assignments = scope
                        .variables
                        .destructure(self.emit, pattern, type_spec, value)?;
                    if has_init {
                        scope.setup.extend(assignments);
                    }
                }
            }
        }
        self.scopes.push(scope);
        Ok(())
    }

    fn iterate(
        &mut self,
        clauses: &[HeldLoopClause],
        parallel: bool,
        assign_at_binding: bool,
    ) -> Result<()> {
        let mut scope = Scope::default();
        let mut drivers = Vec::with_capacity(clauses.len());
        for clause in clauses {
            drivers.push(driver(self.emit, &mut scope.variables, clause, parallel)?);
        }
        if assign_at_binding {
            for driver in &mut drivers {
                scope.setup.extend(driver.take_first(self.emit)?);
            }
        }
        let forms = emit_group(
            self.emit,
            &mut self.accumulators.variables,
            &mut self.state,
            &drivers,
        )?;
        self.body.extend(forms);
        self.scopes.push(scope);
        Ok(())
    }

    fn clause(&mut self, clause: &HeldLoopClause) -> Result<()> {
        match *clause {
            HeldLoopClause::Repeat(count) => {
                let mut scope = Scope::default();
                let form = repeat(self.emit, &mut scope.variables, &self.state, count)?;
                self.body.push(form);
                self.scopes.push(scope);
            }
            HeldLoopClause::While(test) => {
                let end = self.state.end;
                let form = self.emit.through_temporary(test, |emit, test| {
                    let done = emit.form("NOT", &[test])?;
                    let go = emit.form("GO", &[end])?;
                    emit.form("WHEN", &[done, go])
                })?;
                self.body.push(form);
            }
            HeldLoopClause::Until(test) => {
                let end = self.state.end;
                let form = self.emit.through_temporary(test, |emit, test| {
                    let go = emit.form("GO", &[end])?;
                    emit.form("WHEN", &[test, go])
                })?;
                self.body.push(form);
            }
            HeldLoopClause::Always(test) | HeldLoopClause::Never(test) => {
                let nil = self.emit.nil();
                let stop = self.return_from(nil)?;
                let operator = if matches!(clause, HeldLoopClause::Always(_)) {
                    "UNLESS"
                } else {
                    "WHEN"
                };
                let form = self
                    .emit
                    .through_temporary(test, |emit, test| emit.form(operator, &[test, stop]))?;
                self.body.push(form);
                self.accumulators.quantify(true);
            }
            HeldLoopClause::Thereis(test) => {
                let value = self.emit.gensym()?;
                let stop = self.return_from(value)?;
                let when = self.emit.form("WHEN", &[value, stop])?;
                let binding = self.emit.list(&[value, test])?;
                let bindings = self.emit.list(&[binding])?;
                let form = self.emit.form("LET", &[bindings, when])?;
                self.body.push(form);
                self.accumulators.quantify(false);
            }
            HeldLoopClause::Initially(ref forms) => self.initially.extend(forms),
            HeldLoopClause::Finally(ref forms) => self.finally.extend(forms),
            HeldLoopClause::Do(_)
            | HeldLoopClause::Return(_)
            | HeldLoopClause::Accumulate { .. }
            | HeldLoopClause::Conditional { .. } => {
                let mut body = std::mem::take(&mut self.body);
                self.selectable(clause, None, &mut body)?;
                self.body = body;
            }
            // check-added-lines: allow(wildcard) grouped clauses are handled by the caller.
            _ => return Err(ObjectError::TypeError),
        }
        Ok(())
    }

    /// Walk the clauses, taking each `WITH` or `FOR` group as a unit.
    fn clauses(&mut self, clauses: &[HeldLoopClause]) -> Result<()> {
        let mut rest = clauses;
        while let Some((clause, after)) = rest.split_first() {
            rest = after;
            match clause {
                HeldLoopClause::With { .. } => {
                    let length = after
                        .iter()
                        .take_while(|clause| matches!(clause, HeldLoopClause::With { .. }))
                        .count();
                    let (with, after) = after.split_at(length);
                    let mut group = vec![clause.clone()];
                    group.extend_from_slice(with);
                    self.with(&group)?;
                    rest = after;
                }
                HeldLoopClause::ParallelStart => {
                    let length = after
                        .iter()
                        .position(|clause| matches!(clause, HeldLoopClause::ParallelEnd))
                        .ok_or(ObjectError::TypeError)?;
                    let (group, after) = after.split_at(length);
                    self.leading = false;
                    self.iterate(group, true, false)?;
                    rest = after.get(1..).unwrap_or_default();
                }
                HeldLoopClause::WithEnd => {}
                HeldLoopClause::For { .. }
                | HeldLoopClause::Hash { .. }
                | HeldLoopClause::Package { .. }
                | HeldLoopClause::In { .. }
                | HeldLoopClause::Across { .. } => {
                    self.leading = false;
                    self.iterate(std::slice::from_ref(clause), false, false)?;
                }
                HeldLoopClause::EqualsThen { .. } => {
                    // A leading `FOR =` gives its first value to a later
                    // `WITH`, so it is assigned before that variable is bound.
                    self.leading &= after
                        .iter()
                        .any(|clause| matches!(clause, HeldLoopClause::With { .. }));
                    self.iterate(std::slice::from_ref(clause), false, self.leading)?;
                }
                other @ (HeldLoopClause::Initially(_) | HeldLoopClause::Finally(_)) => {
                    self.clause(other)?;
                }
                other => {
                    self.leading = false;
                    self.clause(other)?;
                }
            }
        }
        Ok(())
    }

    /// Whether two clauses bind the same variable.
    fn rebinds_a_variable(&self) -> Result<bool> {
        let mut seen: Vec<Word> = Vec::new();
        for &index in self
            .scopes
            .iter()
            .map(|scope| &scope.variables)
            .chain(std::iter::once(&self.accumulators.variables))
            .flat_map(|variables| &variables.names)
        {
            let word = self.emit.get(index)?;
            if seen.contains(&word) {
                return Ok(true);
            }
            seen.push(word);
        }
        Ok(false)
    }

    fn finish(mut self, start: usize) -> Result<usize> {
        if self.accumulators.invalid || self.rebinds_a_variable()? {
            let condition = self.emit.sym("PROGRAM-ERROR")?;
            let condition = self.emit.quote(condition)?;
            return self.emit.form("ERROR", &[condition]);
        }
        let result = self.accumulators.result(self.emit)?;
        let end = self.state.end;
        let mut tagbody = self.initially;
        tagbody.push(start);
        tagbody.extend(self.body);
        if let Some(first) = self.state.first {
            let nil = self.emit.nil();
            tagbody.push(self.emit.assign(&[(first, nil)])?);
        }
        tagbody.push(self.emit.form("GO", &[start])?);
        tagbody.push(end);
        let mut forms = vec![self.emit.form("TAGBODY", &tagbody)?];
        forms.extend(self.finally);
        forms.push(result);
        let mut nested = self.emit.form("PROGN", &forms)?;

        // (macrolet ((loop-finish () '(go end))) ...)
        let go = self.emit.form("GO", &[end])?;
        let expansion = self.emit.quote(go)?;
        let finish = self.emit.sym("LOOP-FINISH")?;
        let parameters = self.emit.nil();
        let definition = self.emit.list(&[finish, parameters, expansion])?;
        let definitions = self.emit.list(&[definition])?;
        nested = self.emit.form("MACROLET", &[definitions, nested])?;

        // The compiler lets an assignment inside a returning block overwrite a
        // same-named outer variable when the binding is inside that block too,
        // so the loop's variables are bound outside a second block.
        let binds = !self.accumulators.variables.bindings.is_empty()
            || self
                .scopes
                .iter()
                .any(|scope| !scope.variables.bindings.is_empty());
        if binds {
            nested = self.emit.form("BLOCK", &[self.name, nested])?;
        }

        // Accumulators are visible to every clause, so they are outermost.
        let accumulators = Scope {
            variables: std::mem::take(&mut self.accumulators.variables),
            setup: Vec::new(),
        };
        for scope in self
            .scopes
            .into_iter()
            .rev()
            .chain(std::iter::once(accumulators))
        {
            if scope.variables.bindings.is_empty() && scope.setup.is_empty() {
                continue;
            }
            let mut body = vec![self.emit.list(&scope.variables.bindings)?];
            body.extend(scope.variables.declarations);
            body.extend(scope.setup);
            body.push(nested);
            nested = self.emit.form("LET", &body)?;
        }
        self.emit.form("BLOCK", &[self.name, nested])
    }
}

fn expand_simple_loop(emit: &mut Emit<'_>, body: &[Word]) -> Result<usize> {
    let forms = body.iter().map(|&word| emit.word(word)).collect::<Vec<_>>();
    let start = emit.gensym()?;
    let mut tagbody = vec![start];
    tagbody.extend(forms);
    tagbody.push(emit.form("GO", &[start])?);
    let tagbody = emit.form("TAGBODY", &tagbody)?;
    let nil = emit.nil();
    emit.form("BLOCK", &[nil, tagbody])
}

/// Expand a parsed LOOP AST into portable CL primitive forms.
pub fn expand_loop_ast(ctx: &mut ThreadContext, runtime: &Runtime, ast: &LoopAst) -> Result {
    let mut emit = Emit::new(ctx, runtime);
    let expansion = if let Some(body) = &ast.simple_body {
        expand_simple_loop(&mut emit, body)?
    } else {
        // Hold every word of the AST before the first allocation.
        let name = emit.word(ast.name.unwrap_or(Word::NIL));
        let clauses = hold_clauses(&mut emit.held, &ast.clauses);
        let start = emit.gensym()?;
        // The compiler cannot resolve a GO to an uninterned tag that comes out
        // of a MACROLET expansion, so LOOP-FINISH needs an interned one.
        let end = emit.sym("NCL::LOOP-END")?;
        let mut expander = Expander {
            emit: &mut emit,
            name,
            state: Loop { end, first: None },
            scopes: Vec::new(),
            accumulators: Accumulators::default(),
            leading: true,
            body: Vec::new(),
            initially: Vec::new(),
            finally: Vec::new(),
        };
        expander.clauses(&clauses)?;
        expander.finish(start)?
    };
    emit.get(expansion)
}
