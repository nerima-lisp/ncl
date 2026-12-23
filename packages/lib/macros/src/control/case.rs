//! `case`/`ecase`/`ccase` (CLHS 7.6, "Data and Control Flow").

use super::{bindings, form, is_otherwise, progn};
use crate::{elements, fresh_symbol, list, symbol};
use ncl_object::{Handle, HeapRootedWord, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// What a `case` form does when no clause matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mismatch {
    /// `case`: return `nil`.
    Nil,
    /// `ecase`: signal a `type-error`.
    Signal,
    /// `ccase`: signal a `type-error` with a `STORE-VALUE` restart that stores
    /// into the keyplace and tests again.
    Correct,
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
    let retry = if mismatch == Mismatch::Correct {
        let retry = Retry::new(&mut scope, runtime)?;
        let keyplace = scope.root(Local::<Word>::from_word(value.get()));
        let restarted = retry.offer_store_value(&mut scope, runtime, keyplace, branches)?;
        let restarted_word = scope.get(restarted).as_word();
        scope.set(branches, Local::<Word>::from_word(restarted_word));
        Some(retry)
    } else {
        None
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
        let key_values = if key_word.is_cons() {
            elements(scope.context_mut(), key_word)?
        } else {
            vec![key_word]
        };
        let key_values = key_values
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

    let let_bindings_word = scope.get(let_bindings).as_word();
    let branches_word = scope.get(branches).as_word();
    let tested = form(
        scope.context_mut(),
        runtime,
        "LET",
        &[let_bindings_word, branches_word],
    )?;
    let Some(retry) = retry else {
        return Ok(tested);
    };
    let tested = scope.root(Local::<Word>::from_word(tested));
    retry.wrap(&mut scope, runtime, tested)
}

/// The block and tag through which `ccase` tests its keyplace again.
struct Retry<'scope> {
    done: Handle<'scope, Word>,
    again: Handle<'scope, Word>,
}

impl<'scope> Retry<'scope> {
    fn new(scope: &mut Scope<'scope>, runtime: &Runtime) -> Result<Self> {
        let done = fresh(scope, runtime)?;
        let again = fresh(scope, runtime)?;
        Ok(Self { done, again })
    }

    /// `(restart-case signal (store-value (new) (setf keyplace new) (go again)))`.
    fn offer_store_value(
        &self,
        scope: &mut Scope<'scope>,
        runtime: &Runtime,
        keyplace: Handle<'scope, Word>,
        signal: Handle<'scope, Word>,
    ) -> Result<Handle<'scope, Word>> {
        let new_value = fresh(scope, runtime)?;
        let store = node(scope, runtime, "SETF", &[keyplace, new_value])?;
        let transfer = node(scope, runtime, "GO", &[self.again])?;
        let lambda_list = rooted_list(scope, runtime, &[new_value])?;
        let name = symbol(scope.context_mut(), runtime, "STORE-VALUE")?;
        let name = scope.root(Local::<Word>::from_word(name));
        let clause = rooted_list(scope, runtime, &[name, lambda_list, store, transfer])?;
        node(scope, runtime, "RESTART-CASE", &[signal, clause])
    }

    /// `(block done (tagbody again (return-from done tested)))`.
    fn wrap(
        &self,
        scope: &mut Scope<'scope>,
        runtime: &Runtime,
        tested: Handle<'scope, Word>,
    ) -> Result {
        let leave = node(scope, runtime, "RETURN-FROM", &[self.done, tested])?;
        let tagbody = node(scope, runtime, "TAGBODY", &[self.again, leave])?;
        let block = node(scope, runtime, "BLOCK", &[self.done, tagbody])?;
        Ok(scope.get(block).as_word())
    }
}

fn fresh<'scope>(scope: &mut Scope<'scope>, runtime: &Runtime) -> Result<Handle<'scope, Word>> {
    let word = fresh_symbol(scope.context_mut(), runtime)?;
    Ok(scope.root(Local::<Word>::from_word(word)))
}

fn rooted_list<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    items: &[Handle<'scope, Word>],
) -> Result<Handle<'scope, Word>> {
    let words = items
        .iter()
        .map(|item| scope.get(*item).as_word())
        .collect::<Vec<_>>();
    let word = list(scope.context_mut(), runtime, &words)?;
    Ok(scope.root(Local::<Word>::from_word(word)))
}

fn node<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    operator: &str,
    args: &[Handle<'scope, Word>],
) -> Result<Handle<'scope, Word>> {
    let words = args
        .iter()
        .map(|arg| scope.get(*arg).as_word())
        .collect::<Vec<_>>();
    let word = form(scope.context_mut(), runtime, operator, &words)?;
    Ok(scope.root(Local::<Word>::from_word(word)))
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
            if key_word.is_cons() {
                for key in elements(scope.context_mut(), key_word)? {
                    all_keys.push(scope.root(Local::<Word>::from_word(key)));
                }
            } else {
                all_keys.push(scope.root(Local::<Word>::from_word(key_word)));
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
    combinator: &str,
    temporary: Handle<'scope, Word>,
    members: &[Handle<'scope, Word>],
) -> Result<Handle<'scope, Word>> {
    let head = symbol(scope.context_mut(), runtime, combinator)?;
    let head = scope.root(Local::<Word>::from_word(head));
    let mut expected_values = vec![scope.get(head).as_word()];
    for member in members {
        expected_values.push(scope.get(*member).as_word());
    }
    let expected_type = list(scope.context_mut(), runtime, &expected_values)?;
    let expected_type = scope.root(Local::<Word>::from_word(expected_type));
    let expected_type_word = scope.get(expected_type).as_word();
    let expected = form(scope.context_mut(), runtime, "QUOTE", &[expected_type_word])?;
    let expected = scope.root(Local::<Word>::from_word(expected));
    let type_error = symbol(scope.context_mut(), runtime, "TYPE-ERROR")?;
    let error_type = form(scope.context_mut(), runtime, "QUOTE", &[type_error])?;
    let error_type = scope.root(Local::<Word>::from_word(error_type));
    let datum = symbol(scope.context_mut(), runtime, "KEYWORD::DATUM")?;
    let datum = scope.root(Local::<Word>::from_word(datum));
    let expected_type_kw = symbol(scope.context_mut(), runtime, "KEYWORD::EXPECTED-TYPE")?;
    let expected_type_kw = scope.root(Local::<Word>::from_word(expected_type_kw));
    let error_type_word = scope.get(error_type).as_word();
    let datum_word = scope.get(datum).as_word();
    let temporary_word = scope.get(temporary).as_word();
    let expected_type_kw_word = scope.get(expected_type_kw).as_word();
    let expected_word = scope.get(expected).as_word();
    let branch = form(
        scope.context_mut(),
        runtime,
        "ERROR",
        &[
            error_type_word,
            datum_word,
            temporary_word,
            expected_type_kw_word,
            expected_word,
        ],
    )?;
    Ok(scope.root(Local::<Word>::from_word(branch)))
}

#[cfg(test)]
#[path = "case/tests.rs"]
mod tests;
