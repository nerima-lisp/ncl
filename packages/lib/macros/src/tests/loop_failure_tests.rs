use super::r#loop::*;
use super::*;

#[derive(Clone, Copy)]
enum ExpansionCase {
    Destructuring,
    ParallelDestructuring,
    TypedDestructuring,
    WithDestructuring,
    TypedWithDestructuring,
    Package,
    TypedPackage,
    InvalidAccumulator,
}

fn assert_invalid_accumulator_expansion(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    expansion: Word,
) -> Result<(), ObjectError> {
    let actual = elements(ctx, expansion)?;
    assert_eq!(actual.len(), 2);
    assert_eq!(actual[0], symbol(ctx, runtime, "ERROR")?);
    let quoted = elements(ctx, actual[1])?;
    assert_eq!(quoted.len(), 2);
    assert_eq!(quoted[0], symbol(ctx, runtime, "QUOTE")?);
    assert_eq!(quoted[1], symbol(ctx, runtime, "PROGRAM-ERROR")?);
    Ok(())
}

fn sweep_expansion_failure(case: ExpansionCase) -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let for_word = symbol(&mut ctx, &runtime, "FOR")?;
        let with_word = symbol(&mut ctx, &runtime, "WITH")?;
        let first = symbol(&mut ctx, &runtime, "X")?;
        let second = symbol(&mut ctx, &runtime, "Y")?;
        let third = symbol(&mut ctx, &runtime, "Z")?;
        let pattern = list(&mut ctx, &runtime, &[first, second])?;
        let equals = symbol(&mut ctx, &runtime, "=")?;
        let then = symbol(&mut ctx, &runtime, "THEN")?;
        let and = symbol(&mut ctx, &runtime, "AND")?;
        let being = symbol(&mut ctx, &runtime, "BEING")?;
        let each = symbol(&mut ctx, &runtime, "EACH")?;
        let symbol_word = symbol(&mut ctx, &runtime, "SYMBOL")?;
        let in_word = symbol(&mut ctx, &runtime, "IN")?;
        let package = symbol(&mut ctx, &runtime, "COMMON-LISP")?;
        let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
        let input = match case {
            ExpansionCase::WithDestructuring => vec![with_word, pattern, equals, Word::NIL],
            ExpansionCase::TypedWithDestructuring => {
                vec![with_word, pattern, of_type, symbol_word, equals, Word::NIL]
            }
            ExpansionCase::Package => {
                vec![for_word, first, being, each, symbol_word, in_word, package]
            }
            ExpansionCase::TypedPackage => vec![
                for_word,
                first,
                of_type,
                symbol_word,
                being,
                each,
                symbol_word,
                in_word,
                package,
            ],
            ExpansionCase::ParallelDestructuring => vec![
                for_word,
                pattern,
                equals,
                Word::NIL,
                then,
                Word::NIL,
                and,
                third,
                equals,
                Word::NIL,
            ],
            ExpansionCase::TypedDestructuring => vec![
                for_word,
                pattern,
                of_type,
                symbol_word,
                equals,
                Word::NIL,
                then,
                Word::NIL,
            ],
            ExpansionCase::Destructuring => {
                vec![for_word, pattern, equals, Word::NIL, then, Word::NIL]
            }
            ExpansionCase::InvalidAccumulator => {
                let sum = symbol(&mut ctx, &runtime, "SUM")?;
                let collect = symbol(&mut ctx, &runtime, "COLLECT")?;
                vec![sum, Word::fixnum(1), collect, Word::fixnum(2)]
            }
        };
        let success = ncl_object::with_rooted_slice(&mut ctx, &input, |ctx, roots| {
            let ast = parse_loop(ctx, &runtime, roots)?;
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = expand_loop_ast(ctx, &runtime, &ast);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    Ok(false)
                }
                Ok(expansion) => {
                    assert!(expansion.is_cons());
                    if matches!(case, ExpansionCase::InvalidAccumulator) {
                        assert_invalid_accumulator_expansion(ctx, &runtime, expansion)?;
                    }
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        })?;
        if success {
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(ObjectError::Layout)
}

#[test]
fn destructuring_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    sweep_expansion_failure(ExpansionCase::Destructuring)?;
    sweep_expansion_failure(ExpansionCase::ParallelDestructuring)?;
    sweep_expansion_failure(ExpansionCase::TypedDestructuring)
}

#[test]
fn invalid_accumulator_diagnostic_propagates_allocation_failures() -> Result<(), ObjectError> {
    sweep_expansion_failure(ExpansionCase::InvalidAccumulator)
}

#[test]
fn duplicate_variable_requires_a_registered_program_error_class() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let with = symbol(&mut ctx, &runtime, "WITH")?;
    let name = symbol(&mut ctx, &runtime, "X")?;
    let ast = parse_loop(&mut ctx, &runtime, &[with, name, with, name])?;
    assert_eq!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn duplicate_variable_condition_propagates_allocation_failures() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    let with = symbol(&mut ctx, &runtime, "WITH")?;
    let name = symbol(&mut ctx, &runtime, "X")?;
    let input = [with, name, with, name];
    ncl_object::with_rooted_slice(&mut ctx, &input, |ctx, roots| {
        let mut failures = 0;
        for count in 0..512 {
            let ast = parse_loop(ctx, &runtime, roots)?;
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = expand_loop_ast(ctx, &runtime, &ast);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    failures += 1;
                }
                Err(ObjectError::TypeError) => {
                    let condition = ctx.take_pending_condition().ok_or(ObjectError::Layout)?;
                    let class = ncl_conditions::condition_class_of(ctx, condition)
                        .map_err(|_| ObjectError::Layout)?;
                    assert_eq!(
                        Some(class),
                        ncl_conditions::condition_class(ctx, &runtime, "PROGRAM-ERROR")
                    );
                    assert!(failures > 0);
                    assert_eq!(failures, count);
                    return Ok(());
                }
                Err(error) => return Err(error),
                Ok(_) => return Err(ObjectError::Layout),
            }
        }
        Err(ObjectError::Layout)
    })
}

#[test]
fn package_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    sweep_expansion_failure(ExpansionCase::Package)?;
    sweep_expansion_failure(ExpansionCase::TypedPackage)
}

#[test]
fn with_destructuring_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    sweep_expansion_failure(ExpansionCase::WithDestructuring)?;
    sweep_expansion_failure(ExpansionCase::TypedWithDestructuring)
}

#[test]
fn destructuring_rejects_a_type_tree_from_another_heap() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "X")?;
    let pattern = list(&mut ctx, &runtime, &[name])?;

    let foreign_runtime = Runtime::new()?;
    let mut foreign_ctx = ThreadContext::new();
    foreign_ctx.register(&foreign_runtime)?;
    let foreign_type =
        ncl_object::make_cons(&mut foreign_ctx, &foreign_runtime, Word::NIL, Word::NIL)?;
    assert!(matches!(
        ncl_object::car(&ctx, foreign_type),
        Err(ObjectError::Storage(_))
    ));
    assert!(matches!(
        ncl_object::cdr(&ctx, foreign_type),
        Err(ObjectError::Storage(_))
    ));
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::EqualsThen {
            variable: pattern,
            type_spec: Some(foreign_type),
            init: Word::NIL,
            then: None,
        }],
    };
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::Storage(_))
    ));
    let foreign_pattern_ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::EqualsThen {
            variable: foreign_type,
            type_spec: None,
            init: Word::NIL,
            then: None,
        }],
    };
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &foreign_pattern_ast),
        Err(ObjectError::Storage(_))
    ));
    Ok(())
}

#[test]
fn destructuring_rejects_an_invalid_leaf_type() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "X")?;
    let pattern = list(&mut ctx, &runtime, &[name])?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::EqualsThen {
            variable: pattern,
            type_spec: Some(Word::fixnum(42)),
            init: Word::NIL,
            then: None,
        }],
    };
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[derive(Clone, Copy)]
enum ExtraExpansionCase {
    SimpleEquals,
    PatternEquals,
    TypedEquals,
    ForArithmetic,
    In,
    InBy,
    On,
    Across,
    TypedAcross,
    Repeat,
    WhileUntil,
    AlwaysNever,
    Conditional,
    ConditionalElse,
    ConditionalUnless,
    Thereis,
    Return,
    Accumulate,
    InitiallyFinally,
    Named,
    Hash,
    RangedIn,
    RangedTotal,
}

#[expect(
    clippy::too_many_lines,
    reason = "one match builds the token stream for every extra LOOP clause shape"
)]
fn extra_expansion_input(
    case: ExtraExpansionCase,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Vec<Word>, ObjectError> {
    let for_word = symbol(ctx, runtime, "FOR")?;
    let x = symbol(ctx, runtime, "X")?;
    let equals = symbol(ctx, runtime, "=")?;
    let from = symbol(ctx, runtime, "FROM")?;
    let below = symbol(ctx, runtime, "BELOW")?;
    let in_word = symbol(ctx, runtime, "IN")?;
    let across = symbol(ctx, runtime, "ACROSS")?;
    let of_type = symbol(ctx, runtime, "OF-TYPE")?;
    let fixnum = symbol(ctx, runtime, "FIXNUM")?;
    let by = symbol(ctx, runtime, "BY")?;
    let cdr = symbol(ctx, runtime, "CDR")?;
    let on = symbol(ctx, runtime, "ON")?;
    let repeat = symbol(ctx, runtime, "REPEAT")?;
    let while_word = symbol(ctx, runtime, "WHILE")?;
    let until_word = symbol(ctx, runtime, "UNTIL")?;
    let always = symbol(ctx, runtime, "ALWAYS")?;
    let never = symbol(ctx, runtime, "NEVER")?;
    let when = symbol(ctx, runtime, "WHEN")?;
    let unless = symbol(ctx, runtime, "UNLESS")?;
    let do_word = symbol(ctx, runtime, "DO")?;
    let else_word = symbol(ctx, runtime, "ELSE")?;
    let collect = symbol(ctx, runtime, "COLLECT")?;
    let thereis = symbol(ctx, runtime, "THEREIS")?;
    let return_word = symbol(ctx, runtime, "RETURN")?;
    let sum = symbol(ctx, runtime, "SUM")?;
    let initially = symbol(ctx, runtime, "INITIALLY")?;
    let finally = symbol(ctx, runtime, "FINALLY")?;
    let named = symbol(ctx, runtime, "NAMED")?;
    let top = symbol(ctx, runtime, "TOP")?;
    let being = symbol(ctx, runtime, "BEING")?;
    let each = symbol(ctx, runtime, "EACH")?;
    let hash_keys = symbol(ctx, runtime, "HASH-KEYS")?;
    let of = symbol(ctx, runtime, "OF")?;
    let y = symbol(ctx, runtime, "Y")?;
    let into = symbol(ctx, runtime, "INTO")?;
    let integer = symbol(ctx, runtime, "INTEGER")?;
    let range = list(ctx, runtime, &[integer, Word::fixnum(5), Word::fixnum(10)])?;
    Ok(match case {
        ExtraExpansionCase::SimpleEquals => vec![for_word, x, equals, Word::NIL],
        ExtraExpansionCase::PatternEquals => {
            let pattern = list(ctx, runtime, &[x, y])?;
            vec![for_word, pattern, equals, Word::NIL]
        }
        ExtraExpansionCase::TypedEquals => {
            vec![for_word, x, of_type, fixnum, equals, Word::NIL]
        }
        ExtraExpansionCase::ForArithmetic => {
            vec![for_word, x, from, Word::fixnum(0), below, Word::fixnum(1)]
        }
        ExtraExpansionCase::In => vec![for_word, x, in_word, Word::NIL],
        ExtraExpansionCase::InBy => {
            vec![for_word, x, in_word, Word::NIL, by, cdr]
        }
        ExtraExpansionCase::On => vec![for_word, x, on, Word::NIL],
        ExtraExpansionCase::Across => vec![for_word, x, across, Word::NIL],
        ExtraExpansionCase::TypedAcross => {
            vec![for_word, x, of_type, fixnum, across, Word::NIL]
        }
        ExtraExpansionCase::Repeat => vec![repeat, Word::fixnum(1)],
        ExtraExpansionCase::WhileUntil => {
            vec![
                for_word,
                x,
                in_word,
                Word::NIL,
                while_word,
                x,
                until_word,
                x,
            ]
        }
        ExtraExpansionCase::AlwaysNever => {
            vec![for_word, x, in_word, Word::NIL, always, x, never, x]
        }
        ExtraExpansionCase::Conditional => {
            vec![for_word, x, in_word, Word::NIL, when, x, collect, x]
        }
        ExtraExpansionCase::ConditionalElse => {
            vec![
                for_word,
                x,
                in_word,
                Word::NIL,
                when,
                x,
                do_word,
                x,
                else_word,
                collect,
                x,
            ]
        }
        ExtraExpansionCase::ConditionalUnless => {
            vec![for_word, x, in_word, Word::NIL, unless, x, do_word, x]
        }
        ExtraExpansionCase::Thereis => {
            vec![for_word, x, in_word, Word::NIL, thereis, x]
        }
        ExtraExpansionCase::Return => {
            vec![for_word, x, in_word, Word::NIL, return_word, x]
        }
        ExtraExpansionCase::Accumulate => {
            vec![for_word, x, in_word, Word::NIL, sum, x]
        }
        ExtraExpansionCase::InitiallyFinally => vec![
            for_word,
            x,
            in_word,
            Word::NIL,
            initially,
            Word::fixnum(0),
            finally,
            Word::fixnum(0),
        ],
        ExtraExpansionCase::Named => {
            vec![named, top, for_word, x, in_word, Word::NIL, collect, x]
        }
        ExtraExpansionCase::Hash => vec![
            for_word,
            x,
            of_type,
            fixnum,
            being,
            each,
            hash_keys,
            of,
            Word::NIL,
        ],
        ExtraExpansionCase::RangedIn => {
            vec![for_word, x, of_type, range, in_word, Word::NIL]
        }
        ExtraExpansionCase::RangedTotal => {
            vec![sum, Word::fixnum(5), into, x, of_type, range]
        }
    })
}

fn sweep_extra_expansion_failure(case: ExtraExpansionCase) -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let input = extra_expansion_input(case, &mut ctx, &runtime)?;
        let success = ncl_object::with_rooted_slice(&mut ctx, &input, |ctx, roots| {
            let ast = parse_loop(ctx, &runtime, roots)?;
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = expand_loop_ast(ctx, &runtime, &ast);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    Ok(false)
                }
                Ok(expansion) => {
                    assert!(expansion.is_cons());
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        })?;
        if success {
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(ObjectError::Layout)
}

#[test]
fn extra_loop_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    for case in [
        ExtraExpansionCase::SimpleEquals,
        ExtraExpansionCase::PatternEquals,
        ExtraExpansionCase::TypedEquals,
        ExtraExpansionCase::ForArithmetic,
        ExtraExpansionCase::In,
        ExtraExpansionCase::InBy,
        ExtraExpansionCase::On,
        ExtraExpansionCase::Across,
        ExtraExpansionCase::TypedAcross,
        ExtraExpansionCase::Repeat,
        ExtraExpansionCase::WhileUntil,
        ExtraExpansionCase::AlwaysNever,
        ExtraExpansionCase::Conditional,
        ExtraExpansionCase::ConditionalElse,
        ExtraExpansionCase::ConditionalUnless,
        ExtraExpansionCase::Thereis,
        ExtraExpansionCase::Return,
        ExtraExpansionCase::Accumulate,
        ExtraExpansionCase::InitiallyFinally,
        ExtraExpansionCase::Named,
        ExtraExpansionCase::Hash,
        ExtraExpansionCase::RangedIn,
        ExtraExpansionCase::RangedTotal,
    ] {
        sweep_extra_expansion_failure(case)?;
    }
    Ok(())
}

/// A `WITH` variable without a value needs a default of its type. When there is
/// none, the expansion is a type error, unless the heap is exhausted first.
#[test]
fn rejecting_a_type_without_a_default_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let with_word = symbol(&mut ctx, &runtime, "WITH")?;
        let x = symbol(&mut ctx, &runtime, "X")?;
        let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
        let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
        let range = list(
            &mut ctx,
            &runtime,
            &[integer, Word::fixnum(5), Word::fixnum(10)],
        )?;
        let ast = parse_loop(&mut ctx, &runtime, &[with_word, x, of_type, range])?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = expand_loop_ast(&mut ctx, &runtime, &ast);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        if result == Err(ObjectError::TypeError) {
            assert!(count > 0);
            assert!(ctx.take_pending_lisp_error().is_some());
            return Ok(());
        }
        assert_eq!(
            result,
            Err(ObjectError::Storage(
                ncl_object::StorageCondition::CapacityExceeded
            )),
            "allocation {count}"
        );
        assert!(ctx.take_pending_lisp_error().is_none());
    }
    Err(ObjectError::Layout)
}

fn sweep_handler_bind_failure(or_specifier: bool) -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let operator = symbol(&mut ctx, &runtime, "HANDLER-BIND")?;
        let type_error = symbol(&mut ctx, &runtime, "TYPE-ERROR")?;
        let error = symbol(&mut ctx, &runtime, "ERROR")?;
        let condition = if or_specifier {
            let or = symbol(&mut ctx, &runtime, "OR")?;
            list(&mut ctx, &runtime, &[or, type_error, error])?
        } else {
            type_error
        };
        let clause = list(&mut ctx, &runtime, &[condition, Word::NIL])?;
        let clauses = list(&mut ctx, &runtime, &[clause])?;
        let form = list(&mut ctx, &runtime, &[operator, clauses, Word::fixnum(1)])?;
        let callback = crate::callback_for("HANDLER-BIND").ok_or(ObjectError::UndefinedFunction)?;
        let success = ncl_object::with_rooted_slice(&mut ctx, &[form], |ctx, roots| {
            let args = ncl_object::BuiltinArgs::new(roots);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = callback(ctx, &runtime, &args, &mut ncl_object::MultipleValues::new());
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    Ok(false)
                }
                Ok(expansion) => {
                    assert!(expansion.is_cons());
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        })?;
        if success {
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(ObjectError::Layout)
}

#[test]
fn handler_bind_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    sweep_handler_bind_failure(false)?;
    sweep_handler_bind_failure(true)
}

/// Objects stop moving after two collections, so forcing a collection on every
/// allocation cannot expose a stale handler variable. Instead, move the point at
/// which the single allocation-triggered collection happens across the
/// expansion.
#[test]
fn handler_bind_group_expansion_keeps_handler_variables_current_across_collections()
-> Result<(), ObjectError> {
    const THRESHOLD: usize = 256 * 1024;
    for headroom in (0..4096).step_by(16) {
        let runtime = Runtime::with_config(ncl_sys::HeapConfig {
            bytes_considered_between_gcs: THRESHOLD,
            ..ncl_sys::HeapConfig::default()
        })?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let operator = symbol(&mut ctx, &runtime, "HANDLER-BIND")?;
        let type_error = symbol(&mut ctx, &runtime, "TYPE-ERROR")?;
        let error = symbol(&mut ctx, &runtime, "ERROR")?;
        let first = list(&mut ctx, &runtime, &[type_error, Word::NIL])?;
        let second = list(&mut ctx, &runtime, &[error, Word::NIL])?;
        let clauses = list(&mut ctx, &runtime, &[first, second])?;
        let form = list(&mut ctx, &runtime, &[operator, clauses, Word::fixnum(1)])?;
        let callback = crate::callback_for("HANDLER-BIND").ok_or(ObjectError::UndefinedFunction)?;
        ncl_object::with_rooted_slice(&mut ctx, &[form], |ctx, roots| {
            ctx.thread_access().set_conservative_scan_for_test(false);
            ctx.collect(true)?;
            while ctx.thread_access().bytes_cons_since_gc() < THRESHOLD - headroom {
                list(ctx, &runtime, &[Word::NIL])?;
            }
            let args = ncl_object::BuiltinArgs::new(roots);
            let expansion = callback(ctx, &runtime, &args, &mut ncl_object::MultipleValues::new())?;
            let let_form = elements(ctx, expansion)?;
            let bindings = elements(ctx, let_form[1])?;
            let first_variable = elements(ctx, bindings[0])?[0];
            let second_variable = elements(ctx, bindings[1])?[0];
            let token_binding = elements(ctx, bindings[2])?;
            let push = elements(ctx, token_binding[1])?;
            let handlers = elements(ctx, push[2])?;
            assert_eq!(
                &handlers[1..],
                &[first_variable, second_variable],
                "headroom {headroom}"
            );
            Ok::<(), ObjectError>(())
        })?;
    }
    Ok(())
}
