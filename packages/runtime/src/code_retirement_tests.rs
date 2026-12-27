//! Release of published code, observed through the runtime's own heap.

use crate::evaluator::alloc_code_collecting;
use crate::{Runtime, RuntimeError, RuntimeOptions};
use ncl_object::{HeapRootedWord, ObjectError, ThreadContext, Word};
use ncl_sys::{CodeError, CodePtr};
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

/// Link `code` as both the only nested code and the entry code.
fn link_single(runtime: &mut Runtime, code: Word) -> Result<(), RuntimeError> {
    let code = HeapRootedWord::new(&runtime.context, code)?;
    let nested = [(0, code)];
    runtime.evaluation().link_nested_code(&nested, &nested[0].1)
}

#[test]
fn linking_rejects_a_word_that_is_not_code() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    assert!(matches!(
        link_single(&mut runtime, Word::fixnum(0)),
        Err(RuntimeError::Object(_))
    ));
    Ok(())
}

#[test]
fn linking_rejects_code_without_a_constant_vector() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let code = ncl_object::make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    assert!(matches!(
        link_single(&mut runtime, code.into()),
        Err(RuntimeError::Object(_))
    ));
    Ok(())
}

#[test]
fn a_pass_runner_that_removes_every_function_is_reported() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::with_options_and_pass_runner(
        RuntimeOptions::default(),
        |passes: &mut ncl_opt::PassManager, module: &mut ncl_opt::Module| {
            let report = passes.run(module);
            module.functions.clear();
            report
        },
    )?;
    assert!(matches!(
        runtime.eval("(+ 1 2)"),
        Err(RuntimeError::Native(message)) if message == "optimization removed entry function"
    ));
    Ok(())
}

/// Run the retry with `failures` injected capacity errors and report the
/// outcome with the numbers of allocations and collections.
fn allocate_with_exhaustion(failures: usize) -> (Result<usize, RuntimeError>, usize, usize) {
    let (mut attempts, mut collections) = (0, 0);
    let result = alloc_code_collecting(
        8,
        &mut |bytes| {
            attempts += 1;
            if attempts <= failures {
                Err(CodeError::CapacityExceeded)
            } else {
                ncl_sys::alloc_code(bytes)
            }
        },
        &mut || {
            collections += 1;
            Ok(())
        },
    );
    (
        result.map(|code| CodePtr::len(&code)),
        attempts,
        collections,
    )
}

#[test]
fn exhausted_code_capacity_is_retried_once_after_a_collection() {
    assert!(matches!(allocate_with_exhaustion(0), (Ok(8), 1, 0)));
    assert!(matches!(allocate_with_exhaustion(1), (Ok(8), 2, 1)));
    assert!(matches!(allocate_with_exhaustion(2), (Err(_), 2, 1)));
}

#[test]
fn a_failed_collection_stops_the_code_capacity_retry() {
    let mut attempts = 0;
    let result = alloc_code_collecting(
        8,
        &mut |_| {
            attempts += 1;
            Err(CodeError::CapacityExceeded)
        },
        &mut || Err(ObjectError::Layout),
    );
    assert!(matches!(
        result,
        Err(RuntimeError::Object(ObjectError::Layout))
    ));
    assert_eq!(attempts, 1);
}

#[test]
fn other_code_allocation_errors_are_not_retried() {
    let mut collections = 0;
    let result = alloc_code_collecting(0, &mut ncl_sys::alloc_code, &mut || {
        collections += 1;
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(collections, 0);
}
