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
                first,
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
