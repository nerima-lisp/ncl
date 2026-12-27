#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! `WARN` establishes `MUFFLE-WARNING`. The report goes to the process's
//! stderr, so each scenario runs in a child copy of this test binary.

use std::process::Command;

use ncl_conditions::{condition_class, find_restart, invoke_restart_by_name, push_handler};
use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, FunctionObject,
    HeapRootedWord, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word,
    make_string, symbol_function,
};

const SCENARIO: &str = "NCL_WARN_SCENARIO";
const DECLINE: i64 = 0;
const TRANSFER: i64 = 1;

/// A string handler word names the restart to invoke; a fixnum picks another
/// behaviour.
fn handler(
    _runtime: std::ptr::NonNull<()>,
    ctx: &mut ThreadContext,
    handler: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    match handler.as_fixnum() {
        Some(TRANSFER) => {
            ctx.set_non_local_exit(true);
            Ok(Word::NIL)
        }
        Some(_) => Ok(Word::NIL),
        None => ncl_object::with_roots(ctx, &[handler], |ctx, roots| {
            ctx.collect(true)?;
            let name = **roots.first().ok_or(ObjectError::Layout)?;
            invoke_restart_by_name(ctx, name, &[]).map_err(|_| ObjectError::Layout)
        }),
    }
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Word {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>()).unwrap()
}

/// Call `(warn "noisy")` under one `WARNING` handler and return whether a
/// transfer is still pending afterwards.
fn warn_under(scenario: &str) -> bool {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ctx.set_strict_forwarding(true);
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_condition_handler_invoker(handler);

    let restart_name = string(&mut ctx, &runtime, "MUFFLE-WARNING");
    let restart_name = HeapRootedWord::new(&ctx, restart_name).unwrap();
    let behaviour = match scenario {
        "muffle" => restart_name.get(),
        "transfer" => Word::fixnum(TRANSFER),
        _ => Word::fixnum(DECLINE),
    };
    let class = condition_class(&mut ctx, &runtime, "WARNING").unwrap();
    push_handler(&mut ctx, &runtime, class, behaviour).unwrap();

    let message = string(&mut ctx, &runtime, "noisy");
    let message = HeapRootedWord::new(&ctx, message).unwrap();
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP").unwrap();
    let (symbol, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "WARN")
        .unwrap();
    let function = symbol_function(&ctx, symbol).unwrap();
    BuiltinFunctionCaller
        .call_function(
            &mut ctx,
            &runtime,
            FunctionDesignator::Function(FunctionObject::try_from(function).unwrap()),
            FunctionArguments::new(&[message.get()]),
            &mut MultipleValues::default(),
        )
        .unwrap();

    assert_eq!(find_restart(&ctx, restart_name.get()).unwrap(), None);
    ctx.take_non_local_exit()
}

#[test]
fn warn_scenario_child() {
    if let Ok(scenario) = std::env::var(SCENARIO) {
        assert_eq!(warn_under(&scenario), scenario == "transfer");
    }
}

fn stderr_of(scenario: &str) -> String {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "warn_scenario_child", "--nocapture"])
        .env(SCENARIO, scenario)
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    stderr
}

#[test]
fn muffle_warning_suppresses_the_report() {
    assert_eq!(stderr_of("muffle"), "");
}

#[test]
fn a_declined_warning_is_reported() {
    assert_eq!(stderr_of("decline"), "WARNING: noisy\n");
}

#[test]
fn another_transfer_stays_pending_without_a_report() {
    assert_eq!(stderr_of("transfer"), "");
}
