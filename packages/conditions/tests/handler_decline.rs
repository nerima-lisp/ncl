#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! CLHS 9.1.4: a handler that returns declines, so the search continues with
//! the next applicable handler. Only a transfer of control ends it.

use std::cell::RefCell;

use ncl_conditions::{
    ConditionError, condition_class, error, make_condition, push_handler, push_handler_group,
    push_restart, signal, signal_matched,
};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

thread_local! {
    static CALLS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
}

const DECLINE: i64 = 1;
const UNWIND: i64 = 2;
const TRANSFER_AND_RETURN: i64 = 3;
const FAIL: i64 = 4;
const COLLECT_AND_DECLINE: i64 = 5;

/// Each handler word is a fixnum `behaviour * 10 + label`.
fn scripted_handler(
    _runtime: std::ptr::NonNull<()>,
    ctx: &mut ThreadContext,
    handler: Word,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let code = handler.as_fixnum().ok_or(ObjectError::TypeError)?;
    CALLS.with_borrow_mut(|calls| calls.push(code % 10));
    ncl_conditions::condition_class_of(ctx, arguments.first().copied().unwrap())
        .map_err(|_| ObjectError::Layout)?;
    match code / 10 {
        UNWIND => {
            ctx.set_non_local_exit(true);
            Err(ObjectError::NonLocalExit)
        }
        TRANSFER_AND_RETURN => {
            ctx.set_non_local_exit(true);
            Ok(Word::NIL)
        }
        FAIL => Err(ObjectError::TypeError),
        COLLECT_AND_DECLINE => {
            ctx.collect(true)?;
            Ok(Word::NIL)
        }
        _ => Ok(Word::NIL),
    }
}

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_condition_handler_invoker(scripted_handler);
    CALLS.with_borrow_mut(Vec::clear);
    (runtime, ctx)
}

/// Install `(class, behaviour, label)` handlers outermost first.
fn install(runtime: &Runtime, ctx: &mut ThreadContext, handlers: &[(&str, i64, i64)]) {
    for &(class, behaviour, label) in handlers {
        let class = condition_class(ctx, runtime, class).unwrap();
        push_handler(ctx, runtime, class, Word::fixnum(behaviour * 10 + label)).unwrap();
    }
}

fn condition(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
    let class = condition_class(ctx, runtime, name).unwrap();
    make_condition(ctx, runtime, class, &[]).unwrap()
}

fn calls() -> Vec<i64> {
    CALLS.with_borrow(Clone::clone)
}

#[test]
fn declining_handlers_all_run_innermost_first_and_error_stays_unhandled() {
    let (runtime, mut ctx) = setup();
    install(
        &runtime,
        &mut ctx,
        &[("ERROR", DECLINE, 1), ("ERROR", DECLINE, 2)],
    );
    let head = ctx.condition_handler_head();
    let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

    assert_eq!(error(&mut ctx, condition), Err(ConditionError::Unhandled));
    assert_eq!(calls(), [2, 1]);
    assert!(ctx.take_non_local_exit());
    assert_eq!(ctx.condition_handler_head(), head);
}

#[test]
fn a_transfer_of_control_ends_the_search() {
    for behaviour in [UNWIND, TRANSFER_AND_RETURN] {
        let (runtime, mut ctx) = setup();
        install(
            &runtime,
            &mut ctx,
            &[
                ("ERROR", DECLINE, 1),
                ("ERROR", behaviour, 2),
                ("ERROR", DECLINE, 3),
            ],
        );
        let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

        assert_eq!(signal_matched(&mut ctx, condition), Ok(true));
        assert_eq!(calls(), [3, 2]);
        assert!(ctx.take_non_local_exit());
    }
}

#[test]
fn search_skips_restarts_and_unrelated_classes_after_a_decline() {
    let (runtime, mut ctx) = setup();
    install(&runtime, &mut ctx, &[("ERROR", UNWIND, 1)]);
    push_restart(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    install(
        &runtime,
        &mut ctx,
        &[("WARNING", UNWIND, 2), ("ERROR", DECLINE, 3)],
    );
    let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

    signal(&mut ctx, condition).unwrap();
    assert_eq!(calls(), [3, 1]);
    assert!(ctx.take_non_local_exit());
}

#[test]
fn a_declined_warning_is_still_muffled_and_reports_no_match() {
    let (runtime, mut ctx) = setup();
    install(&runtime, &mut ctx, &[("WARNING", DECLINE, 1)]);
    let warning = condition(&runtime, &mut ctx, "SIMPLE-WARNING");

    assert_eq!(signal_matched(&mut ctx, warning), Ok(false));
    signal(&mut ctx, warning).unwrap();
    assert_eq!(calls(), [1, 1]);
}

#[test]
fn a_handler_failure_stops_the_search_and_propagates() {
    let (runtime, mut ctx) = setup();
    install(
        &runtime,
        &mut ctx,
        &[("ERROR", DECLINE, 1), ("ERROR", FAIL, 2)],
    );
    let head = ctx.condition_handler_head();
    let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

    assert_eq!(
        signal(&mut ctx, condition),
        Err(ConditionError::Object(ObjectError::TypeError))
    );
    assert_eq!(calls(), [2]);
    assert_eq!(ctx.condition_handler_head(), head);
}

#[test]
fn a_collection_in_a_declining_handler_does_not_strand_the_search() {
    let (runtime, mut ctx) = setup();
    ctx.set_strict_forwarding(true);
    install(
        &runtime,
        &mut ctx,
        &[
            ("ERROR", COLLECT_AND_DECLINE, 1),
            ("ERROR", COLLECT_AND_DECLINE, 2),
            ("ERROR", COLLECT_AND_DECLINE, 3),
        ],
    );
    let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

    assert_eq!(signal(&mut ctx, condition), Err(ConditionError::Unhandled));
    assert_eq!(calls(), [3, 2, 1]);
}

#[test]
fn a_decline_reaches_the_next_handler_of_the_same_group_and_then_outer_ones() {
    let (runtime, mut ctx) = setup();
    install(&runtime, &mut ctx, &[("ERROR", DECLINE, 1)]);
    let class = condition_class(&mut ctx, &runtime, "ERROR").unwrap();
    push_handler_group(
        &mut ctx,
        &runtime,
        &[
            (class, Word::fixnum(DECLINE * 10 + 2)),
            (class, Word::fixnum(DECLINE * 10 + 3)),
        ],
    )
    .unwrap();
    let condition = condition(&runtime, &mut ctx, "SIMPLE-ERROR");

    assert_eq!(signal(&mut ctx, condition), Err(ConditionError::Unhandled));
    assert_eq!(calls(), [2, 3, 1]);
}
