//! Release of published code, observed through the runtime's own heap.

use crate::Runtime;
use ncl_object::{ThreadContext, Word};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[test]
fn discarded_code_leaves_the_registry() -> Result<(), crate::RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(defun churn (n) (dotimes (i n) (compile nil (list 'lambda '(x) (list '+ 'x i)))))",
    )?;
    runtime.context.collect(true)?;
    let before = runtime
        .context
        .thread_access()
        .managed_code_count_for_test();

    // At least two ranges of one page each per compilation: more than 64 MiB
    // of code with 4 KiB pages.
    runtime.eval("(churn 9000)")?;
    // Passing the budget made collections due, so the loop itself released code.
    assert!(
        runtime
            .context
            .thread_access()
            .managed_code_count_for_test()
            < before + 9000
    );
    runtime.context.collect(true)?;

    assert_eq!(
        runtime
            .context
            .thread_access()
            .managed_code_count_for_test(),
        before
    );
    Ok(())
}

/// Compile and call in a loop while another thread of the same heap collects.
fn compile_and_call_under_collection() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("{error:?}"))?;
    let object = Rc::clone(&runtime.object);
    let shared: &ncl_object::Runtime = &object;
    let done = AtomicBool::new(false);
    let collections = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let collector = scope.spawn(|| {
            let mut context = ThreadContext::new();
            context.register(shared)?;
            while !done.load(Ordering::Acquire) {
                context.collect(true)?;
                collections.fetch_add(1, Ordering::Relaxed);
                std::thread::yield_now();
            }
            Ok::<(), ncl_object::ObjectError>(())
        });
        let collector_stopped = || collector.is_finished();
        let mut calls = || {
            let before = runtime
                .context
                .thread_access()
                .managed_code_count_for_test();
            for i in 0..200 {
                if i == 100 {
                    // Two more collections include one that started after the
                    // calls so far; it released their code.
                    let seen = collections.load(Ordering::Relaxed);
                    runtime.context.thread_access().enter_native();
                    while collections.load(Ordering::Relaxed) < seen + 2 {
                        if collector_stopped() {
                            break;
                        }
                        std::thread::yield_now();
                    }
                    runtime.context.thread_access().leave_native();
                    let managed = runtime
                        .context
                        .thread_access()
                        .managed_code_count_for_test();
                    if managed >= before + 100 {
                        return Err(format!("no code released: {before} then {managed}"));
                    }
                }
                let source = format!(
                    "(funcall (compile nil '(lambda (x) \
                       (labels ((ev (k) (if (= k 0) x (od (- k 1)))) \
                                (od (k) (ev k))) \
                         (ev {i})))) \
                      {i})"
                );
                let value = runtime
                    .eval(&source)
                    .map_err(|error| format!("call {i}: {error:?}"))?;
                if value != Word::fixnum(i) {
                    return Err(format!(
                        "call {i} returned {}",
                        runtime.format_result(value)
                    ));
                }
            }
            Ok(())
        };
        let outcome = calls();
        // A native thread is already stopped, so the collector can finish.
        runtime.context.thread_access().enter_native();
        done.store(true, Ordering::Release);
        let collected = collector.join();
        runtime.context.thread_access().leave_native();
        match collected {
            Ok(Ok(())) => outcome,
            other => Err(format!("collector: {other:?}")),
        }
    })?;
    if collections.load(Ordering::Relaxed) == 0 {
        return Err("no collection ran beside the calls".to_owned());
    }
    Ok(())
}

#[test]
fn two_threads_compile_and_call_while_others_collect() -> Result<(), String> {
    let workers: Vec<_> = (0..2)
        .map(|_| std::thread::spawn(compile_and_call_under_collection))
        .collect();
    for worker in workers {
        worker.join().map_err(|_| "worker panicked".to_owned())??;
    }
    Ok(())
}
