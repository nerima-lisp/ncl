//! `CHECK-TYPE` and `ASSERT`, expanded into loops around `RESTART-CASE`.

use super::handler_bind::symbol_named;
use super::handler_case::{Tree, build, call, cons_list, form, fresh, intern, word_handle};
use super::restart_case::{expand_restart_case, intern_keyword};
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// Expand `(check-type place type &optional string)` into a loop that signals a
/// `TYPE-ERROR` with a `STORE-VALUE` restart until `place` has the type.
///
/// A literal place cannot be assigned, so it is tested once and the restart
/// only returns.
pub(super) fn expand_check_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    let mut scope = Scope::new(ctx);
    let place_word = *values.first().ok_or(ObjectError::TypeError)?;
    let place = word_handle(&mut scope, place_word);
    let type_spec = word_handle(&mut scope, *values.get(1).ok_or(ObjectError::TypeError)?);
    let assignable = is_assignable(scope.context(), place_word)?;

    let quoted_type = form(&mut scope, runtime, "QUOTE", &[type_spec])?;
    let typep = form(&mut scope, runtime, "TYPEP", &[place, quoted_type])?;
    let condition = build_type_error_form(&mut scope, runtime, place, quoted_type)?;
    let signal_error = form(&mut scope, runtime, "ERROR", &[condition])?;
    let new_value = fresh(&mut scope, runtime)?;
    let lambda_list = cons_list(&mut scope, runtime, &[new_value])?;
    let restart_name = intern(&mut scope, runtime, "STORE-VALUE")?;
    let body = if assignable {
        form(&mut scope, runtime, "SETF", &[place, new_value])?
    } else {
        new_value
    };
    let clause = cons_list(&mut scope, runtime, &[restart_name, lambda_list, body])?;
    let restart_case_words = [
        scope.get(signal_error).as_word(),
        scope.get(clause).as_word(),
    ];
    let restart_case_word =
        expand_restart_case(scope.context_mut(), runtime, &restart_case_words, Word::NIL)?;
    let restart_case = word_handle(&mut scope, restart_case_word);
    let expansion = if assignable {
        repeat_until(&mut scope, runtime, typep, restart_case)?
    } else {
        call(
            "UNLESS",
            vec![
                Tree::Held(typep),
                Tree::Held(restart_case),
                Tree::List(Vec::new()),
            ],
        )
    };
    let expansion = build(&mut scope, runtime, &expansion)?;
    Ok(scope.get(expansion).as_word())
}

/// Evaluate `body` until `test` is true and return `NIL`. The block and the tag
/// are uninterned, so a `RETURN` or `GO` in either form keeps its own target.
fn repeat_until<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    test: Handle<'ctx>,
    body: Handle<'ctx>,
) -> std::result::Result<Tree<'ctx>, ObjectError> {
    let block = fresh(scope, runtime)?;
    let tag = fresh(scope, runtime)?;
    let leave = call(
        "RETURN-FROM",
        vec![Tree::Held(block), Tree::List(Vec::new())],
    );
    let tagbody = call(
        "TAGBODY",
        vec![
            Tree::Held(tag),
            call("IF", vec![Tree::Held(test), leave]),
            Tree::Held(body),
            call("GO", vec![Tree::Held(tag)]),
        ],
    );
    Ok(call("BLOCK", vec![Tree::Held(block), tagbody]))
}

/// Whether `place` names something `SETF` can assign: a variable other than a
/// constant, or a form other than a quotation.
fn is_assignable(ctx: &ThreadContext, place: Word) -> std::result::Result<bool, ObjectError> {
    if place.is_cons() {
        return Ok(!symbol_named(ctx, ncl_object::car(ctx, place)?, "QUOTE"));
    }
    if place == Word::NIL || place == Word::TRUE {
        return Ok(false);
    }
    let Ok(name) = ncl_object::symbol_name(ctx, place) else {
        return Ok(false);
    };
    Ok(ncl_object::string_length(ctx, name)? > 0 && !ncl_object::symbol_is_constant(ctx, place)?)
}

fn build_type_error_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    datum: Handle<'ctx>,
    expected_type: Handle<'ctx>,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let type_error_symbol = intern(scope, runtime, "TYPE-ERROR")?;
    let quoted_type_error = form(scope, runtime, "QUOTE", &[type_error_symbol])?;
    let datum_keyword = intern_keyword(scope, runtime, "DATUM")?;
    let expected_keyword = intern_keyword(scope, runtime, "EXPECTED-TYPE")?;
    form(
        scope,
        runtime,
        "MAKE-CONDITION",
        &[
            quoted_type_error,
            datum_keyword,
            datum,
            expected_keyword,
            expected_type,
        ],
    )
}

/// Expand `(assert test-form (place*) datum-form*)` (the `(place*)` and
/// `datum-form*` are both optional) into a loop that signals an error offering
/// a `CONTINUE` restart until `test-form` is true. The places are not prompted
/// for.
pub(super) fn expand_assert(ctx: &mut ThreadContext, runtime: &Runtime, values: &[Word]) -> Result {
    let mut scope = Scope::new(ctx);
    let test_form = word_handle(&mut scope, *values.first().ok_or(ObjectError::TypeError)?);
    let has_datum = values.len() > 2;
    let error_call = if has_datum {
        let datum_words: Vec<Local<'_>> = values
            .get(2..)
            .ok_or(ObjectError::TypeError)?
            .iter()
            .copied()
            .map(Local::from_word)
            .collect();
        let datum_handles = scope.root_many(&datum_words);
        form(&mut scope, runtime, "ERROR", datum_handles.as_slice())?
    } else {
        let message = ncl_object::make_string(
            scope.context_mut(),
            runtime,
            &"assertion failed".chars().collect::<Vec<_>>(),
        )?;
        let message_handle = word_handle(&mut scope, message);
        form(&mut scope, runtime, "ERROR", &[message_handle])?
    };
    let continue_name = intern(&mut scope, runtime, "CONTINUE")?;
    let empty_lambda_list = word_handle(&mut scope, Word::NIL);
    let nil_body = word_handle(&mut scope, Word::NIL);
    let clause = cons_list(
        &mut scope,
        runtime,
        &[continue_name, empty_lambda_list, nil_body],
    )?;
    // Call `expand_restart_case` directly rather than building a
    // `(RESTART-CASE ...)` form for later re-expansion: `RESTART-CASE`'s own
    // clauses are separate top-level arguments (unlike `RESTART-BIND`'s,
    // which are one wrapped list), so this needs exactly
    // `[protected-form, clause]`, not a clause further wrapped in a list.
    let restart_case_words = [scope.get(error_call).as_word(), scope.get(clause).as_word()];
    let restart_case_word =
        expand_restart_case(scope.context_mut(), runtime, &restart_case_words, Word::NIL)?;
    let restart_case_form = word_handle(&mut scope, restart_case_word);
    let expansion = repeat_until(&mut scope, runtime, test_form, restart_case_form)?;
    let expansion = build(&mut scope, runtime, &expansion)?;
    Ok(scope.get(expansion).as_word())
}
