//! `case`/`ecase`/`ccase` (CLHS 7.6, "Data and Control Flow").

use super::handler_case::{Tree, build, call, fresh_all};
use super::{bindings, form, is_otherwise, progn};
use crate::{elements, fresh_symbol, symbol};
use ncl_object::{Handle, HeapRootedWord, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// What a `case` or `typecase` form does when no clause matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mismatch {
    /// `case`, `typecase`: return `nil`.
    Nil,
    /// `ecase`, `etypecase`: signal a `type-error`.
    Signal,
    /// `ccase`, `ctypecase`: signal a `type-error` with a `STORE-VALUE` restart
    /// that stores into the keyplace and tests again.
    Correct,
}

/// The block and tag through which a corrected form tests its place again.
pub(super) struct Retry<'scope> {
    done: Handle<'scope, Word>,
    again: Handle<'scope, Word>,
}

impl<'scope> Retry<'scope> {
    /// Offer a `STORE-VALUE` restart around `signal` that stores into
    /// `keyplace` and repeats the form passed to [`Self::repeat`].
    pub(super) fn offer(
        scope: &mut Scope<'scope>,
        runtime: &Runtime,
        keyplace: Handle<'scope, Word>,
        signal: Handle<'scope, Word>,
    ) -> Result<(Handle<'scope, Word>, Self)> {
        let [done, again, new_value] = fresh_all(scope, runtime)?;
        let store = call("SETF", vec![Tree::Held(keyplace), Tree::Held(new_value)]);
        let restart = Tree::List(vec![
            Tree::Symbol("STORE-VALUE"),
            Tree::List(vec![Tree::Held(new_value)]),
            store,
            call("GO", vec![Tree::Held(again)]),
        ]);
        let signal = call("RESTART-CASE", vec![Tree::Held(signal), restart]);
        Ok((build(scope, runtime, &signal)?, Self { done, again }))
    }

    /// Return the values of `tested`, starting it over after each correction.
    pub(super) fn repeat(self, tested: Tree<'scope>) -> Tree<'scope> {
        let leave = call("RETURN-FROM", vec![Tree::Held(self.done), tested]);
        let tagbody = call("TAGBODY", vec![Tree::Held(self.again), leave]);
        call("BLOCK", vec![Tree::Held(self.done), tagbody])
    }
}

/// Expand `case`, `ecase` or `ccase`. The `type-error` of the last two names
/// the accepted keys as a `(member ...)` type.
///
/// Only `case` has a default clause, headed by `t` or `otherwise`; `ecase` and
/// `ccase` treat both as ordinary keys (CLHS `case`).
pub(super) fn case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[HeapRootedWord],
    mismatch: Mismatch,
) -> Result {
    let (value, clauses) = values.split_first().ok_or(ObjectError::TypeError)?;
    let mut scope = Scope::new(ctx);
    let temporary_word = fresh_symbol(scope.context_mut(), runtime)?;
    let temporary = scope.root(Local::<Word>::from_word(temporary_word));
    let temporary_word = scope.get(temporary).as_word();
    let let_bindings = bindings(
        scope.context_mut(),
        runtime,
        &[(temporary_word, value.get())],
    )?;
    let let_bindings = scope.root(Local::<Word>::from_word(let_bindings));

    let errorp = mismatch != Mismatch::Nil;
    let (all_keys, parsed_clauses) = prescan_clauses(&mut scope, runtime, clauses, errorp)?;

    let branches = if errorp {
        type_error_branch(&mut scope, runtime, "MEMBER", temporary, &all_keys)?
    } else {
        scope.root(Local::<Word>::from_word(Word::NIL))
    };
    let (branches, retry) = if mismatch == Mismatch::Correct {
        let keyplace = scope.root(Local::<Word>::from_word(value.get()));
        let (signal, retry) = Retry::offer(&mut scope, runtime, keyplace, branches)?;
        (signal, Some(retry))
    } else {
        (branches, None)
    };

    for clause in parsed_clauses.iter().rev() {
        let body_values = clause
            .body
            .iter()
            .map(|body| scope.get(*body).as_word())
            .collect::<Vec<_>>();
        let body_word = progn(scope.context_mut(), runtime, &body_values)?;
        let body = scope.root(Local::<Word>::from_word(body_word));
        if clause.is_default {
            let body_word = scope.get(body).as_word();
            scope.set(branches, Local::<Word>::from_word(body_word));
            continue;
        }

        let key_word = scope.get(clause.keys).as_word();
        let key_values = clause_keys(scope.context_mut(), key_word)?
            .into_iter()
            .map(|key| scope.root(Local::<Word>::from_word(key)))
            .collect::<Vec<_>>();
        let mut tests = Vec::with_capacity(key_values.len());
        for key in key_values {
            let key_word = scope.get(key).as_word();
            let quote = form(scope.context_mut(), runtime, "QUOTE", &[key_word])?;
            let quote = scope.root(Local::<Word>::from_word(quote));
            let temporary_word = scope.get(temporary).as_word();
            let quote_word = scope.get(quote).as_word();
            let test = form(
                scope.context_mut(),
                runtime,
                "EQL",
                &[temporary_word, quote_word],
            )?;
            tests.push(scope.root(Local::<Word>::from_word(test)));
        }
        let test = or_tests(&mut scope, runtime, &tests)?;
        let test = scope.root(Local::<Word>::from_word(test));
        let test_word = scope.get(test).as_word();
        let body_word = scope.get(body).as_word();
        let branches_word = scope.get(branches).as_word();
        let branch = form(
            scope.context_mut(),
            runtime,
            "IF",
            &[test_word, body_word, branches_word],
        )?;
        scope.set(branches, Local::<Word>::from_word(branch));
    }

    let tested = call("LET", vec![Tree::Held(let_bindings), Tree::Held(branches)]);
    let expansion = match retry {
        Some(retry) => retry.repeat(tested),
        None => tested,
    };
    let expansion = build(&mut scope, runtime, &expansion)?;
    Ok(scope.get(expansion).as_word())
}

fn prescan_clauses<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    clauses: &[HeapRootedWord],
    errorp: bool,
) -> Result<(Vec<Handle<'scope, Word>>, Vec<ParsedClause<'scope>>)> {
    // Keep parsed values rooted while the remaining clauses are inspected.
    let true_symbol = symbol(scope.context_mut(), runtime, "T")?;
    let true_symbol = scope.root(Local::<Word>::from_word(true_symbol));
    let mut all_keys = Vec::new();
    let mut parsed_clauses = Vec::with_capacity(clauses.len());
    for clause in clauses {
        let parts = elements(scope.context_mut(), clause.get())?;
        let (key_word, body_words) = parts.split_first().ok_or(ObjectError::TypeError)?;
        let keys = scope.root(Local::<Word>::from_word(*key_word));
        let body = body_words
            .iter()
            .copied()
            .map(|word| scope.root(Local::<Word>::from_word(word)))
            .collect::<Vec<_>>();
        let key_word = scope.get(keys).as_word();
        // Source forms carry the symbol T; forms built from values carry `Word::TRUE`.
        let is_default = !errorp
            && (key_word == Word::TRUE
                || key_word == scope.get(true_symbol).as_word()
                || is_otherwise(scope.context(), key_word)?);
        if !is_default {
            for key in clause_keys(scope.context_mut(), key_word)? {
                all_keys.push(scope.root(Local::<Word>::from_word(key)));
            }
        }
        parsed_clauses.push(ParsedClause {
            keys,
            body,
            is_default,
        });
    }
    Ok((all_keys, parsed_clauses))
}

/// The keys that `designator`, the head of a clause, stands for.
///
/// `nil` is the empty list of keys, not a key (CLHS `case`).
fn clause_keys(ctx: &mut ThreadContext, designator: Word) -> Result<Vec<Word>> {
    if designator.is_cons() || designator == Word::NIL {
        elements(ctx, designator)
    } else {
        Ok(vec![designator])
    }
}

fn or_tests<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    values: &[Handle<'scope, Word>],
) -> Result {
    match values {
        [] => Ok(Word::NIL),
        [value] => Ok(scope.get(*value).as_word()),
        [value, rest @ ..] => {
            let temporary_word = fresh_symbol(scope.context_mut(), runtime)?;
            let temporary = scope.root(Local::<Word>::from_word(temporary_word));
            let temporary_word = scope.get(temporary).as_word();
            let value_word = scope.get(*value).as_word();
            let binding = bindings(
                scope.context_mut(),
                runtime,
                &[(temporary_word, value_word)],
            )?;
            let binding = scope.root(Local::<Word>::from_word(binding));
            let next = or_tests(scope, runtime, rest)?;
            let next = scope.root(Local::<Word>::from_word(next));
            let temporary_word = scope.get(temporary).as_word();
            let next_word = scope.get(next).as_word();
            let test = form(
                scope.context_mut(),
                runtime,
                "IF",
                &[temporary_word, temporary_word, next_word],
            )?;
            let test = scope.root(Local::<Word>::from_word(test));
            let binding_word = scope.get(binding).as_word();
            let test_word = scope.get(test).as_word();
            form(
                scope.context_mut(),
                runtime,
                "LET",
                &[binding_word, test_word],
            )
        }
    }
}

struct ParsedClause<'scope> {
    keys: Handle<'scope, Word>,
    body: Vec<Handle<'scope, Word>>,
    is_default: bool,
}

/// Build the `error` form signalling that `temporary` is not of the type
/// `(combinator members...)`.
pub(super) fn type_error_branch<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    combinator: &'static str,
    temporary: Handle<'scope, Word>,
    members: &[Handle<'scope, Word>],
) -> Result<Handle<'scope, Word>> {
    let expected_type = call(
        combinator,
        members.iter().copied().map(Tree::Held).collect(),
    );
    let error = call(
        "ERROR",
        vec![
            call("QUOTE", vec![Tree::Symbol("TYPE-ERROR")]),
            Tree::Symbol("KEYWORD::DATUM"),
            Tree::Held(temporary),
            Tree::Symbol("KEYWORD::EXPECTED-TYPE"),
            call("QUOTE", vec![expected_type]),
        ],
    );
    build(scope, runtime, &error)
}

#[cfg(test)]
#[path = "case/tests.rs"]
mod tests;
