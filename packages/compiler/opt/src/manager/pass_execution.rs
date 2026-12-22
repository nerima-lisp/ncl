use super::allocation_counter::AllocationCounter;
use super::baseline::Baseline;
use super::provenance::new_module_provenance_errors;
use super::{
    FunctionPass, Module, ModulePass, PassError, PassEvent, PassReport, PassStat, PassVerification,
};
use ncl_ir::Function;
use std::time::Instant;

pub(super) trait PassObserver {
    const ENABLED: bool;

    fn observe(&mut self, event: &PassEvent);
}

impl<F: FnMut(&PassEvent)> PassObserver for F {
    const ENABLED: bool = true;

    fn observe(&mut self, event: &PassEvent) {
        self(event);
    }
}

pub(super) struct DisabledPassObserver;

impl PassObserver for DisabledPassObserver {
    const ENABLED: bool = false;

    fn observe(&mut self, _event: &PassEvent) {}
}

pub(super) struct PassRunContext<'a, C, O> {
    pub(super) iteration: usize,
    pub(super) verify: bool,
    pub(super) baseline: &'a mut Baseline,
    pub(super) report: &'a mut PassReport,
    pub(super) observer: &'a mut O,
    pub(super) counter: &'a mut C,
}

struct FunctionPassOutcome {
    result: Result<bool, PassError>,
    elapsed: std::time::Duration,
}

fn run_function_pass_body(
    pass: &mut dyn FunctionPass,
    function: &mut Function,
    snapshot: &Module,
) -> FunctionPassOutcome {
    let started = Instant::now();
    let result = pass.run(function, snapshot);
    let elapsed = started.elapsed();
    FunctionPassOutcome { result, elapsed }
}

pub(super) fn run_function_pass<C, O>(
    pass: &mut dyn FunctionPass,
    module: &mut Module,
    index: usize,
    context: PassRunContext<'_, C, O>,
) -> Result<(bool, bool), PassError>
where
    C: AllocationCounter,
    O: PassObserver,
{
    let PassRunContext {
        iteration,
        verify,
        baseline,
        report,
        observer,
        counter,
    } = context;
    let pass_name = pass.name().to_owned();
    let function = module
        .functions
        .get_mut(index)
        .ok_or_else(|| PassError::new(&pass_name, "function index out of bounds"))?;
    let function_name = function.name.clone();
    let allocation_before = if C::ENABLED {
        Some(counter.before_pass())
    } else {
        None
    };
    let FunctionPassOutcome { result, elapsed } =
        run_function_pass_body(pass, function, baseline.module());
    let allocated_bytes = if C::ENABLED {
        counter.after_pass(allocation_before.flatten())
    } else {
        None
    };
    let candidate = baseline.check(index, function);
    let new_errors = &candidate.added_errors;
    let did_change = match result {
        Ok(changed) => changed,
        Err(error) => {
            let invocation = PassInvocation::for_function(
                iteration,
                function_name,
                pass_name,
                false,
                elapsed,
                allocated_bytes,
            );
            if new_errors.is_empty() {
                return Err(report_pass_error(invocation, error, observer));
            }
            baseline.restore(index, function);
            return Ok(report_rollback(
                invocation,
                report,
                observer,
                &format!("{new_errors:?}; pass error: {}", error.message),
            ));
        }
    };
    if !new_errors.is_empty() {
        baseline.restore(index, function);
        return Ok(report_rollback(
            PassInvocation::for_function(
                iteration,
                function_name,
                pass_name,
                false,
                elapsed,
                allocated_bytes,
            ),
            report,
            observer,
            &format!("{new_errors:?}"),
        ));
    }
    baseline.accept(index, function, candidate);
    report.stats.push(PassStat {
        pass: pass_name.clone(),
        changed: did_change,
        elapsed,
    });
    if O::ENABLED {
        let changed = verify_and_notify(
            baseline,
            verify,
            PassInvocation::for_function(
                iteration,
                function_name,
                pass_name,
                did_change,
                elapsed,
                allocated_bytes,
            ),
            observer,
        )?;
        return Ok((changed, false));
    }
    verify_after(verify, &pass_name, baseline)?;
    Ok((did_change, false))
}

fn report_rollback<O: PassObserver>(
    invocation: PassInvocation,
    report: &mut PassReport,
    observer: &mut O,
    detail: &str,
) -> (bool, bool) {
    let message = format!(
        "provenance verification rolled back {}: {detail}",
        invocation.pass
    );
    report.stats.push(PassStat {
        pass: invocation.pass.clone(),
        changed: false,
        elapsed: invocation.elapsed,
    });
    if O::ENABLED {
        observer.observe(&PassEvent {
            iteration: invocation.iteration,
            function: invocation.function,
            pass: invocation.pass,
            changed: Some(invocation.changed),
            verification: PassVerification::RolledBack(message.clone()),
            elapsed: invocation.elapsed,
            allocated_bytes: invocation.allocated_bytes,
            error: Some(message),
        });
    }
    (false, true)
}

pub(super) fn run_module_pass<C, O>(
    pass: &mut dyn ModulePass,
    module: &mut Module,
    context: PassRunContext<'_, C, O>,
) -> Result<(bool, bool), PassError>
where
    C: AllocationCounter,
    O: PassObserver,
{
    let PassRunContext {
        iteration,
        verify,
        baseline,
        report,
        observer,
        counter,
    } = context;
    let pass_name = pass.name().to_owned();
    let allocation_before = if C::ENABLED {
        counter.before_pass()
    } else {
        None
    };
    let started = Instant::now();
    let result = pass.run(module);
    let elapsed = started.elapsed();
    let allocated_bytes = if C::ENABLED {
        counter.after_pass(allocation_before)
    } else {
        None
    };
    let new_errors = new_module_provenance_errors(baseline.module(), module);
    let did_change = match result {
        Ok(changed) => changed,
        Err(error) => {
            let invocation =
                PassInvocation::for_module(iteration, pass_name, false, elapsed, allocated_bytes);
            if new_errors.is_empty() {
                return Err(report_pass_error(invocation, error, observer));
            }
            module.clone_from(baseline.module());
            return Ok(report_rollback(
                invocation,
                report,
                observer,
                &format!("{new_errors:?}; pass error: {}", error.message),
            ));
        }
    };
    if !new_errors.is_empty() {
        module.clone_from(baseline.module());
        return Ok(report_rollback(
            PassInvocation::for_module(iteration, pass_name, false, elapsed, allocated_bytes),
            report,
            observer,
            &format!("{new_errors:?}"),
        ));
    }
    *baseline = Baseline::new(module);
    report.stats.push(PassStat {
        pass: pass_name.clone(),
        changed: did_change,
        elapsed,
    });
    if O::ENABLED {
        let changed = verify_and_notify(
            baseline,
            verify,
            PassInvocation::for_module(iteration, pass_name, did_change, elapsed, allocated_bytes),
            observer,
        )?;
        return Ok((changed, false));
    }
    verify_after(verify, &pass_name, baseline)?;
    Ok((did_change, false))
}

struct PassInvocation {
    iteration: usize,
    function: Option<String>,
    pass: String,
    changed: bool,
    elapsed: std::time::Duration,
    allocated_bytes: Option<u128>,
}

impl PassInvocation {
    const fn for_function(
        iteration: usize,
        function: String,
        pass: String,
        changed: bool,
        elapsed: std::time::Duration,
        allocated_bytes: Option<u128>,
    ) -> Self {
        Self {
            iteration,
            function: Some(function),
            pass,
            changed,
            elapsed,
            allocated_bytes,
        }
    }

    const fn for_module(
        iteration: usize,
        pass: String,
        changed: bool,
        elapsed: std::time::Duration,
        allocated_bytes: Option<u128>,
    ) -> Self {
        Self {
            iteration,
            function: None,
            pass,
            changed,
            elapsed,
            allocated_bytes,
        }
    }
}

fn report_pass_error<O: PassObserver>(
    invocation: PassInvocation,
    error: PassError,
    observer: &mut O,
) -> PassError {
    let error = PassError::new(&invocation.pass, error.message);
    if O::ENABLED {
        observer.observe(&PassEvent {
            iteration: invocation.iteration,
            function: invocation.function,
            pass: invocation.pass,
            changed: None,
            verification: PassVerification::NotRun,
            elapsed: invocation.elapsed,
            allocated_bytes: invocation.allocated_bytes,
            error: Some(error.message.clone()),
        });
    }
    error
}

fn verify_and_notify<O: PassObserver>(
    baseline: &mut Baseline,
    verify: bool,
    invocation: PassInvocation,
    observer: &mut O,
) -> Result<bool, PassError> {
    match verify_after(verify, &invocation.pass, baseline) {
        Ok(()) => {
            if O::ENABLED {
                observer.observe(&PassEvent {
                    iteration: invocation.iteration,
                    function: invocation.function,
                    pass: invocation.pass,
                    changed: Some(invocation.changed),
                    verification: if verify {
                        PassVerification::Passed
                    } else {
                        PassVerification::Skipped
                    },
                    elapsed: invocation.elapsed,
                    allocated_bytes: invocation.allocated_bytes,
                    error: None,
                });
            }
        }
        Err(error) => {
            if O::ENABLED {
                observer.observe(&PassEvent {
                    iteration: invocation.iteration,
                    function: invocation.function,
                    pass: invocation.pass,
                    changed: Some(invocation.changed),
                    verification: PassVerification::Failed(error.message.clone()),
                    elapsed: invocation.elapsed,
                    allocated_bytes: invocation.allocated_bytes,
                    error: Some(error.message.clone()),
                });
            }
            return Err(error);
        }
    }
    Ok(invocation.changed)
}

fn verify_after(enabled: bool, pass: &str, baseline: &mut Baseline) -> Result<(), PassError> {
    if enabled {
        baseline
            .verify()
            .map_err(|message| PassError::new(pass, message))?;
    }
    Ok(())
}
