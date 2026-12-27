use super::*;

fn accumulate(kind: r#loop::AccumulatorKind, form: Word) -> r#loop::LoopClause {
    r#loop::LoopClause::Accumulate {
        kind,
        form,
        variable: None,
        type_spec: None,
    }
}

#[test]
fn loop_clause_expansion_survives_gc_stress_and_strict_forwarding() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);

    let named = symbol(&mut ctx, &runtime, "LOOP-BLOCK")?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let y = symbol(&mut ctx, &runtime, "Y")?;
    let z = symbol(&mut ctx, &runtime, "Z")?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let value = symbol(&mut ctx, &runtime, "VALUE")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let do_form = list(&mut ctx, &runtime, &[x])?;
    let initial_form = list(&mut ctx, &runtime, &[y])?;
    let final_form = list(&mut ctx, &runtime, &[z])?;
    let ast = r#loop::LoopAst {
        name: Some(named),
        simple_body: None,
        clauses: vec![
            r#loop::LoopClause::With {
                variable: x,
                type_spec: None,
                has_init: true,
                init: Word::fixnum(0),
            },
            r#loop::LoopClause::For(r#loop::ForClause {
                variable: y,
                type_spec: None,
                has_init: true,
                init: Word::fixnum(0),
                step: Some(Word::fixnum(1)),
                direction: Some(r#loop::StepDirection::UpFrom),
                limit: Some((r#loop::LimitDirection::Below, Word::fixnum(2))),
                order: [
                    r#loop::ArithmeticPart::Start,
                    r#loop::ArithmeticPart::Limit,
                    r#loop::ArithmeticPart::By,
                ],
            }),
            r#loop::LoopClause::Hash(r#loop::HashClause {
                variable: key,
                type_spec: None,
                kind: r#loop::HashIterationKind::Key,
                table,
                using: Some((r#loop::HashIterationKind::Value, value)),
            }),
            r#loop::LoopClause::Repeat(Word::fixnum(1)),
            r#loop::LoopClause::While(x),
            r#loop::LoopClause::Until(y),
            r#loop::LoopClause::Initially(vec![initial_form]),
            r#loop::LoopClause::Finally(vec![final_form]),
            r#loop::LoopClause::Do(vec![do_form]),
            accumulate(r#loop::AccumulatorKind::Collect, x),
            accumulate(r#loop::AccumulatorKind::Append, x),
            accumulate(r#loop::AccumulatorKind::Nconc, x),
            accumulate(r#loop::AccumulatorKind::Count, x),
            accumulate(r#loop::AccumulatorKind::Sum, x),
            accumulate(r#loop::AccumulatorKind::Maximize, x),
            accumulate(r#loop::AccumulatorKind::Minimize, x),
            r#loop::LoopClause::Return(z),
        ],
    };
    ctx.set_gc_stress(true);
    let mut expansion = r#loop::expand_loop_ast(&mut ctx, &runtime, &ast)?;
    let root = ncl_object::push_root(&mut ctx, &mut expansion);
    // A stale stack alias would pin the expansion's page and keep it in place.
    ctx.thread_access().set_conservative_scan_for_test(false);
    // Inverted so that the saved word is not itself a reference to the expansion.
    let inverted_before_gc = !expansion.bits();
    let length_before_gc = elements(&mut ctx, expansion)?.len();
    ctx.collect(true)?;
    // Conservative aliases may be pinned; verify each registered slot after collection.
    // check-added-lines: allow(panic) test-only assertion
    assert!(
        ctx.thread_access()
            .registered_root_slots_are_live_and_forwarded_for_test()
    );
    // check-added-lines: allow(panic) test-only assertion
    assert_ne!(!expansion.bits(), inverted_before_gc);
    // check-added-lines: allow(panic) test-only assertion
    assert!(length_before_gc > 0);
    // check-added-lines: allow(panic) test-only assertion
    assert_eq!(elements(&mut ctx, expansion)?.len(), length_before_gc);
    // check-added-lines: allow(panic) test-only assertion
    assert!(ncl_object::pop_root(&mut ctx, root));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the test checks all registered macro expansions in one GC-stress and forwarding scenario"
)]
fn all_registered_macro_expansions_survive_gc_stress_and_forwarding() -> Result<(), ObjectError> {
    fn form(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &str,
        args: &[Word],
    ) -> Result<Word, ObjectError> {
        let mut operator = symbol(ctx, runtime, name)?;
        ncl_object::with_root(ctx, &mut operator, |ctx, operator| {
            let mut values = Vec::with_capacity(args.len() + 1);
            values.push(*operator);
            values.extend_from_slice(args);
            list(ctx, runtime, &values)
        })
    }

    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);

    let mut roots = Vec::new();
    macro_rules! root {
        ($value:expr) => {
            roots.push(ncl_object::push_root(&mut ctx, $value));
        };
    }

    let mut x = symbol(&mut ctx, &runtime, "X")?;
    root!(&mut x);
    let mut y = symbol(&mut ctx, &runtime, "Y")?;
    root!(&mut y);
    let mut t = symbol(&mut ctx, &runtime, "T")?;
    root!(&mut t);
    let mut special = symbol(&mut ctx, &runtime, "SPECIAL")?;
    root!(&mut special);
    let one = Word::fixnum(1);
    let mut clause_keys = list(&mut ctx, &runtime, &[one])?;
    root!(&mut clause_keys);
    let mut clause = list(&mut ctx, &runtime, &[clause_keys, t])?;
    root!(&mut clause);
    let mut type_clause = list(&mut ctx, &runtime, &[t, t])?;
    root!(&mut type_clause);
    let mut handler_clause = list(&mut ctx, &runtime, &[t, t])?;
    root!(&mut handler_clause);
    let mut handler_clauses = list(&mut ctx, &runtime, &[handler_clause])?;
    root!(&mut handler_clauses);
    let mut do_variable = list(&mut ctx, &runtime, &[x, Word::fixnum(0), one])?;
    root!(&mut do_variable);
    let mut do_variables = list(&mut ctx, &runtime, &[do_variable])?;
    root!(&mut do_variables);
    let mut do_symbols_spec = list(&mut ctx, &runtime, &[x, t])?;
    root!(&mut do_symbols_spec);
    let mut do_end = list(&mut ctx, &runtime, &[t, x])?;
    root!(&mut do_end);
    let mut prog_variable = list(&mut ctx, &runtime, &[x, Word::fixnum(0)])?;
    root!(&mut prog_variable);
    let mut prog_variables = list(&mut ctx, &runtime, &[prog_variable])?;
    root!(&mut prog_variables);
    let mut destructuring_lambda_list = list(&mut ctx, &runtime, &[x])?;
    root!(&mut destructuring_lambda_list);
    let mut multiple_value_setq_variables = list(&mut ctx, &runtime, &[x, y])?;
    root!(&mut multiple_value_setq_variables);
    let mut dolist_spec = list(&mut ctx, &runtime, &[x, Word::NIL])?;
    root!(&mut dolist_spec);
    let mut dotimes_spec = list(&mut ctx, &runtime, &[x, one])?;
    root!(&mut dotimes_spec);
    let mut for_keyword = symbol(&mut ctx, &runtime, "FOR")?;
    root!(&mut for_keyword);
    let mut from_keyword = symbol(&mut ctx, &runtime, "FROM")?;
    root!(&mut from_keyword);
    let mut to_keyword = symbol(&mut ctx, &runtime, "TO")?;
    root!(&mut to_keyword);
    let mut do_keyword = symbol(&mut ctx, &runtime, "DO")?;
    root!(&mut do_keyword);
    let mut input_stream_spec = list(&mut ctx, &runtime, &[x, x])?;
    root!(&mut input_stream_spec);
    let mut output_stream_spec = list(&mut ctx, &runtime, &[x])?;
    root!(&mut output_stream_spec);
    let mut open_file_spec = list(&mut ctx, &runtime, &[x, x])?;
    root!(&mut open_file_spec);
    // A `(name (var) body)`-shaped clause, the common shape for both
    // `HANDLER-CASE` and `RESTART-CASE` clauses.
    let mut binding_clause = list(&mut ctx, &runtime, &[x, destructuring_lambda_list, x])?;
    root!(&mut binding_clause);
    let mut restart_bind_binding = list(&mut ctx, &runtime, &[x, x])?;
    root!(&mut restart_bind_binding);
    let mut restart_bind_clauses = list(&mut ctx, &runtime, &[restart_bind_binding])?;
    root!(&mut restart_bind_clauses);
    let mut with_simple_restart_heading = list(&mut ctx, &runtime, &[x, x])?;
    root!(&mut with_simple_restart_heading);
    let mut define_condition_parents = list(&mut ctx, &runtime, &[t])?;
    root!(&mut define_condition_parents);
    let mut declaim_specifier = list(&mut ctx, &runtime, &[special, x])?;
    root!(&mut declaim_specifier);
    let mut declaim_declarations = list(&mut ctx, &runtime, &[declaim_specifier])?;
    root!(&mut declaim_declarations);
    let mut format_control = ncl_object::make_string(&mut ctx, &runtime, &['~', 'A'])?;
    root!(&mut format_control);
    let nil = Word::NIL;
    let mut logical_block_spec = list(&mut ctx, &runtime, &[x, nil])?;
    root!(&mut logical_block_spec);
    let mut cases: Vec<(&str, Box<Word>)> = Vec::with_capacity(MACROS.len());
    macro_rules! case {
        ($name:literal, $operator:literal, [$($arg:expr),* $(,)?]) => {{
            let input = form(&mut ctx, &runtime, $operator, &[$($arg),*])?;
            cases.push(($name, Box::new(input)));
            let case_slot = cases.last_mut().ok_or(ObjectError::TypeError)?.1.as_mut();
            root!(case_slot);
        }};
    }
    case!("AND", "AND", [t, x]);
    case!("CASE", "CASE", [x, clause]);
    case!("CCASE", "CCASE", [x, clause]);
    case!("COND", "COND", [clause]);
    case!("CTYPECASE", "CTYPECASE", [x, type_clause]);
    case!("DECF", "DECF", [x, one]);
    case!("DECLAIM", "DECLAIM", [declaim_declarations]);
    case!("DEFCONSTANT", "DEFCONSTANT", [x, one]);
    case!(
        "DEFINE-COMPILER-MACRO",
        "DEFINE-COMPILER-MACRO",
        [x, nil, t]
    );
    case!("DEFINE-SETF-EXPANDER", "DEFINE-SETF-EXPANDER", [x, nil, t]);
    case!("DEFINE-SYMBOL-MACRO", "DEFINE-SYMBOL-MACRO", [x, one]);
    case!("DEFMACRO", "DEFMACRO", [x, nil, t]);
    case!("DEFPACKAGE", "DEFPACKAGE", [x]);
    case!("DEFUN", "DEFUN", [x, nil, t]);
    case!("DEFTYPE", "DEFTYPE", [x, nil, t]);
    case!("DEFPARAMETER", "DEFPARAMETER", [x, one]);
    case!("DEFSETF", "DEFSETF", [x, y]);
    case!("DEFVAR", "DEFVAR", [x, one]);
    case!(
        "DESTRUCTURING-BIND",
        "DESTRUCTURING-BIND",
        [destructuring_lambda_list, x, x]
    );
    case!("DO", "DO", [do_variables, do_end, x]);
    case!("DO*", "DO*", [do_variables, do_end, x]);
    case!("DOLIST", "DOLIST", [dolist_spec, x]);
    case!("DOTIMES", "DOTIMES", [dotimes_spec, x]);
    case!("DO-SYMBOLS", "DO-SYMBOLS", [do_symbols_spec]);
    case!(
        "DO-EXTERNAL-SYMBOLS",
        "DO-EXTERNAL-SYMBOLS",
        [do_symbols_spec]
    );
    case!("DO-ALL-SYMBOLS", "DO-ALL-SYMBOLS", [do_symbols_spec]);
    case!(
        "WITH-PACKAGE-ITERATOR",
        "WITH-PACKAGE-ITERATOR",
        [do_symbols_spec, x]
    );
    case!(
        "WITH-HASH-TABLE-ITERATOR",
        "WITH-HASH-TABLE-ITERATOR",
        [do_symbols_spec, x]
    );
    case!("ECASE", "ECASE", [x, clause]);
    case!("ETYPECASE", "ETYPECASE", [x, type_clause]);
    case!("FORMATTER", "FORMATTER", [format_control]);
    case!("IN-PACKAGE", "IN-PACKAGE", [x]);
    case!("INCF", "INCF", [x, one]);
    case!("HANDLER-BIND", "HANDLER-BIND", [handler_clauses, x]);
    case!("HANDLER-CASE", "HANDLER-CASE", [x, binding_clause]);
    case!("IGNORE-ERRORS", "IGNORE-ERRORS", [x]);
    case!("RESTART-BIND", "RESTART-BIND", [restart_bind_clauses, x]);
    case!("RESTART-CASE", "RESTART-CASE", [x, binding_clause]);
    case!(
        "WITH-SIMPLE-RESTART",
        "WITH-SIMPLE-RESTART",
        [with_simple_restart_heading, x]
    );
    case!("CHECK-TYPE", "CHECK-TYPE", [x, t]);
    case!("ASSERT", "ASSERT", [x]);
    case!(
        "DEFINE-CONDITION",
        "DEFINE-CONDITION",
        [x, define_condition_parents, nil]
    );
    case!(
        "LOOP",
        "LOOP",
        [
            for_keyword,
            x,
            from_keyword,
            one,
            to_keyword,
            one,
            do_keyword,
            x
        ]
    );
    case!(
        "MULTIPLE-VALUE-BIND",
        "MULTIPLE-VALUE-BIND",
        [destructuring_lambda_list, x, x]
    );
    case!("MULTIPLE-VALUE-LIST", "MULTIPLE-VALUE-LIST", [x]);
    case!(
        "MULTIPLE-VALUE-SETQ",
        "MULTIPLE-VALUE-SETQ",
        [multiple_value_setq_variables, x]
    );
    case!("NTH-VALUE", "NTH-VALUE", [Word::fixnum(0), x]);
    case!("OR", "OR", [x, y]);
    case!("POP", "POP", [x]);
    case!(
        "PPRINT-EXIT-IF-LIST-EXHAUSTED",
        "PPRINT-EXIT-IF-LIST-EXHAUSTED",
        []
    );
    case!(
        "PPRINT-LOGICAL-BLOCK",
        "PPRINT-LOGICAL-BLOCK",
        [logical_block_spec, x]
    );
    case!("PPRINT-POP", "PPRINT-POP", []);
    case!("PROG", "PROG", [prog_variables, x]);
    case!("PROG*", "PROG*", [prog_variables, x]);
    case!("PROG1", "PROG1", [x, y]);
    case!("PROG2", "PROG2", [x, y]);
    case!("PSETF", "PSETF", [x, one]);
    case!("PSETQ", "PSETQ", [x, one, y, one]);
    case!("PUSH", "PUSH", [one, x]);
    case!("PUSHNEW", "PUSHNEW", [one, x]);
    case!("QUASIQUOTE", "QUASIQUOTE", [x]);
    case!("REMF", "REMF", [x, y]);
    case!("RETURN", "RETURN", [x]);
    case!("ROTATEF", "ROTATEF", [x, y]);
    case!("SETF", "SETF", [x, one]);
    case!("SHIFTF", "SHIFTF", [x, y, one]);
    case!("TYPECASE", "TYPECASE", [x, type_clause]);
    case!("UNLESS", "UNLESS", [x, y]);
    case!("WHEN", "WHEN", [x, y]);
    case!(
        "WITH-INPUT-FROM-STRING",
        "WITH-INPUT-FROM-STRING",
        [input_stream_spec, x]
    );
    case!("WITH-OPEN-FILE", "WITH-OPEN-FILE", [open_file_spec, x]);
    case!("WITH-OPEN-STREAM", "WITH-OPEN-STREAM", [open_file_spec, x]);
    case!(
        "WITH-OUTPUT-TO-STRING",
        "WITH-OUTPUT-TO-STRING",
        [output_stream_spec, x]
    );
    case!("WITH-STANDARD-IO-SYNTAX", "WITH-STANDARD-IO-SYNTAX", [x]);
    case!("LAMBDA", "LAMBDA", [nil, x]);
    case!("STEP", "STEP", [x]);
    case!("TIME", "TIME", [x]);
    case!("TRACE", "TRACE", [x]);
    case!("UNTRACE", "UNTRACE", [x]);
    case!("WITH-COMPILATION-UNIT", "WITH-COMPILATION-UNIT", [nil]);
    case!("WITH-CONDITION-RESTARTS", "WITH-CONDITION-RESTARTS", [x, y, x]);
    assert_eq!(cases.len(), MACROS.len());
    ctx.set_gc_stress(true);
    let case_words: Vec<_> = cases.iter().map(|(_, input)| **input).collect();
    let result = ncl_object::with_roots(&mut ctx, &case_words, |ctx, roots| {
        let mut moved_objects = 0;
        for ((name, _), input_root) in cases.iter().zip(roots) {
            let mut values = ncl_object::MultipleValues::new();
            let arg_words = [**input_root];
            let args = ncl_object::BuiltinArgs::new(&arg_words);
            let expanded = callback_for(name).ok_or(ObjectError::UndefinedFunction)?(
                ctx,
                &runtime,
                &args,
                &mut values,
            )?;
            let mut expanded = expanded;
            let expanded_root = ncl_object::push_root(ctx, &mut expanded);
            ctx.collect(true)?;
            moved_objects += ctx.thread_access().moved_objects_last_gc_for_test();
            // Conservative aliases may be pinned; verify each registered slot after collection.
            // check-added-lines: allow(panic) test-only assertion
            assert!(
                ctx.thread_access()
                    .registered_root_slots_are_live_and_forwarded_for_test()
            );
            let expanded_elements = elements(ctx, expanded)?;
            assert!(!expanded_elements.is_empty(), "{name}");
            assert!(ncl_object::pop_root(ctx, expanded_root));
        }
        // Conservative pinning and generational aging can leave one collection with nothing movable.
        // check-added-lines: allow(panic) test-only assertion
        assert!(
            moved_objects > 0,
            "GC stress moved no objects across registered macro expansions"
        );
        Ok(())
    });
    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
    result
}

#[test]
fn loop_conditional_clause_expansion_survives_gc_stress_and_strict_forwarding()
-> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);

    let i = symbol(&mut ctx, &runtime, "I")?;
    let oddp = symbol(&mut ctx, &runtime, "ODDP")?;
    let oddp_call = list(&mut ctx, &runtime, &[oddp, i])?;
    let ast = r#loop::LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![
            r#loop::LoopClause::For(r#loop::ForClause {
                variable: i,
                type_spec: None,
                has_init: true,
                init: Word::fixnum(1),
                step: None,
                direction: Some(r#loop::StepDirection::From),
                limit: Some((r#loop::LimitDirection::To, Word::fixnum(10))),
                order: [
                    r#loop::ArithmeticPart::Start,
                    r#loop::ArithmeticPart::Limit,
                    r#loop::ArithmeticPart::By,
                ],
            }),
            r#loop::LoopClause::Conditional {
                kind: r#loop::ConditionalKind::When,
                test: oddp_call,
                then: vec![r#loop::LoopClause::Accumulate {
                    kind: r#loop::AccumulatorKind::Collect,
                    form: i,
                    variable: None,
                    type_spec: None,
                }],
                otherwise: vec![],
            },
        ],
    };
    ctx.set_gc_stress(true);
    let mut expansion = r#loop::expand_loop_ast(&mut ctx, &runtime, &ast)?;
    let root = ncl_object::push_root(&mut ctx, &mut expansion);
    ctx.collect(true)?;
    // check-added-lines: allow(panic) test-only assertion
    assert!(!elements(&mut ctx, expansion)?.is_empty());
    // check-added-lines: allow(panic) test-only assertion
    assert!(ncl_object::pop_root(&mut ctx, root));
    Ok(())
}

#[test]
fn registration_rejects_an_unregistered_context() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert!(register(&runtime, &mut ctx).is_err());
    Ok(())
}

