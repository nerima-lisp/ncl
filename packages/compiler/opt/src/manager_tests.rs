use super::tests_support::{Fixture, caller, leaf};
use crate::{
    FunctionPass, InlineDirectCalls, Module, ModulePass, PassError, PassManager,
    PassManagerOptions, PassResult,
};
use ncl_ir::{Constant, ConstantIndex, Function, Op, OpKind, Terminator, Ty, ValueId};

#[path = "manager/baseline_tests.rs"]
mod baseline_tests;
#[path = "manager/pass_execution_tests.rs"]
mod pass_execution_tests;
#[path = "manager/provenance_tests.rs"]
mod provenance_tests;

fn record_events(events: &mut Vec<crate::PassEvent>) -> impl FnMut(&crate::PassEvent) + '_ {
    move |event| events.push(event.clone())
}

#[derive(Debug)]
struct TogglePass {
    changed: bool,
}

impl FunctionPass for TogglePass {
    fn name(&self) -> &'static str {
        "toggle"
    }
    fn run(&mut self, _function: &mut Function, _module: &Module) -> PassResult {
        let changed = self.changed;
        self.changed = false;
        Ok(changed)
    }
}

#[derive(Debug)]
struct ModuleToggle;
impl ModulePass for ModuleToggle {
    fn name(&self) -> &'static str {
        "module-toggle"
    }
    fn run(&mut self, _module: &mut Module) -> PassResult {
        Ok(false)
    }
}

#[derive(Debug)]
struct FailingPass;
impl FunctionPass for FailingPass {
    fn name(&self) -> &'static str {
        "failing"
    }
    fn run(&mut self, _function: &mut Function, _module: &Module) -> PassResult {
        Err(PassError::new("inner", "boom"))
    }
}

#[derive(Debug)]
struct InvalidatingPass;
impl FunctionPass for InvalidatingPass {
    fn name(&self) -> &'static str {
        "invalidating"
    }
    fn run(&mut self, function: &mut Function, _module: &Module) -> PassResult {
        function.blocks[0].ops.push(Op {
            results: vec![(ValueId(0), Ty::Word)],
            kind: OpKind::Move { value: ValueId(0) },
            loc: None,
        });
        Ok(true)
    }
}

#[test]
fn manager_reports_module_passes_limits_and_errors() {
    let options = PassManagerOptions {
        max_iterations: 1,
        verify_after_each_pass: true,
    };
    let mut manager = PassManager::with_options(options);
    manager.add_function_pass(TogglePass { changed: true });
    manager.add_module_pass(ModuleToggle);
    let report = manager
        .run(&mut Module {
            functions: vec![leaf()],
        })
        .fixture();
    assert!(report.hit_iteration_limit);
    assert_eq!(report.stats.len(), 2);
    let options = PassManagerOptions::default().without_verification();
    let mut manager = PassManager::with_options(options);
    manager.add_function_pass(FailingPass);
    let Err(error) = manager.run(&mut Module {
        functions: vec![leaf()],
    }) else {
        std::process::exit(1)
    };
    assert_eq!(error.pass, "failing");
    assert!(error.to_string().contains("failing"));
}

#[derive(Debug)]
struct RenamingPass;

impl FunctionPass for RenamingPass {
    fn name(&self) -> &'static str {
        "rename"
    }

    fn run(&mut self, function: &mut ncl_ir::Function, _module: &Module) -> PassResult {
        function.name.push_str("-renamed");
        Ok(true)
    }
}

#[test]
fn manager_rolls_back_whole_pipeline_after_verifier_error() {
    let original = Module {
        functions: vec![leaf()],
    };
    let mut module = original.clone();
    let mut manager = PassManager::new();
    manager.add_function_pass(RenamingPass);
    manager.add_function_pass(InvalidatingPass);
    let mut events = Vec::new();
    let result = manager.run_with_observer(&mut module, record_events(&mut events));
    let Err(error) = result else {
        std::process::exit(1)
    };

    assert_eq!(error.pass, "invalidating");
    assert!(error.message.contains("DuplicateValue"));
    assert_eq!(module.functions, original.functions);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].pass, "rename");
    assert_eq!(events[0].changed, Some(true));
    assert_eq!(events[1].pass, "invalidating");
    assert_eq!(events[1].changed, Some(true));
    assert!(matches!(
        events[1].verification,
        crate::PassVerification::Failed(_)
    ));
    assert!(
        events[1]
            .error
            .as_deref()
            .is_some_and(|message| message.contains("DuplicateValue"))
    );
}

#[derive(Debug)]
struct ProvenanceInvalidatingPass {
    fail_after_invalidation: bool,
}

impl FunctionPass for ProvenanceInvalidatingPass {
    fn name(&self) -> &'static str {
        "provenance-invalidating"
    }

    fn run(&mut self, function: &mut Function, _module: &Module) -> PassResult {
        function.blocks[0].ops.insert(
            0,
            Op {
                results: Vec::new(),
                kind: OpKind::Safepoint,
                loc: None,
            },
        );
        if self.fail_after_invalidation {
            Err(PassError::new("inner", "rejected address liveness"))
        } else {
            Ok(true)
        }
    }
}

#[derive(Debug)]
struct ProvenanceInvalidatingModulePass;

impl ModulePass for ProvenanceInvalidatingModulePass {
    fn name(&self) -> &'static str {
        "provenance-invalidating-module"
    }

    fn run(&mut self, module: &mut Module) -> PassResult {
        module.functions[0].blocks[0].ops.insert(
            0,
            Op {
                results: Vec::new(),
                kind: OpKind::Safepoint,
                loc: None,
            },
        );
        Ok(true)
    }
}

fn address_leaf() -> Function {
    let mut function = leaf();
    function.name = "address-leaf".into();
    function.params[0].ty = Ty::Address;
    function.blocks[0].ops[0].kind = OpKind::Convert {
        op: ncl_ir::Convert::AddressToWord,
        value: ValueId(0),
    };
    function
}

#[test]
fn manager_rolls_back_and_skips_provenance_invalidating_pass() {
    for fail_after_invalidation in [false, true] {
        let original = address_leaf();
        assert!(ncl_ir::verify(&original).is_ok());

        let options = PassManagerOptions {
            max_iterations: 2,
            verify_after_each_pass: false,
        };
        let mut manager = PassManager::with_options(options);
        manager.add_function_pass(TogglePass { changed: true });
        manager.add_function_pass(ProvenanceInvalidatingPass {
            fail_after_invalidation,
        });
        let mut module = Module {
            functions: vec![original.clone()],
        };
        let mut events = Vec::new();
        let report = manager
            .run_with_observer(&mut module, record_events(&mut events))
            .fixture();

        assert_eq!(report.iterations, 2);
        assert_eq!(module.functions, vec![original]);
        let rollback_events = events
            .iter()
            .filter(|event| event.pass == "provenance-invalidating")
            .collect::<Vec<_>>();
        assert_eq!(rollback_events.len(), 1);
        assert_eq!(rollback_events[0].changed, Some(false));
        assert!(matches!(
            &rollback_events[0].verification,
            crate::PassVerification::RolledBack(message)
                if message.contains("AddressLiveAcross")
        ));
        assert!(
            rollback_events[0]
                .error
                .as_deref()
                .is_some_and(|message| message.contains("AddressLiveAcross"))
        );
    }
}

#[test]
fn manager_rolls_back_and_skips_provenance_invalidating_module_pass() {
    let original = address_leaf();
    assert!(ncl_ir::verify(&original).is_ok());

    let mut manager = PassManager::with_options(PassManagerOptions {
        max_iterations: 2,
        verify_after_each_pass: false,
    });
    manager.add_function_pass(TogglePass { changed: true });
    manager.add_module_pass(ProvenanceInvalidatingModulePass);
    let mut module = Module {
        functions: vec![original.clone()],
    };
    let mut events = Vec::new();
    let report = manager
        .run_with_observer(&mut module, record_events(&mut events))
        .fixture();

    assert_eq!(report.iterations, 2);
    assert_eq!(module.functions, vec![original]);
    let rollback_events = events
        .iter()
        .filter(|event| event.pass == "provenance-invalidating-module")
        .collect::<Vec<_>>();
    assert_eq!(rollback_events.len(), 1);
    assert_eq!(rollback_events[0].function, None);
    assert_eq!(rollback_events[0].changed, Some(false));
    assert!(matches!(
        &rollback_events[0].verification,
        crate::PassVerification::RolledBack(message)
            if message.contains("AddressLiveAcross")
    ));
}

#[test]
fn default_pipeline_registers_gc_safe_passes_in_order() {
    let mut manager = PassManager::new();
    manager.add_default_optimization_pipeline();
    let report = manager
        .run(&mut Module {
            functions: vec![leaf()],
        })
        .fixture();
    let names = report
        .stats
        .iter()
        .map(|stat| stat.pass.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        vec![
            "sccp",
            "type-effect",
            "inline-direct-calls",
            "global-value-numbering",
            "dead-code-elimination"
        ]
    );
}

#[test]
fn observer_reports_pass_context_and_verification() {
    let mut manager = PassManager::with_options(PassManagerOptions {
        max_iterations: 1,
        verify_after_each_pass: true,
    });
    manager.add_function_pass(TogglePass { changed: true });
    let mut events = Vec::new();
    manager
        .run_with_observer(
            &mut Module {
                functions: vec![leaf()],
            },
            record_events(&mut events),
        )
        .fixture();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].iteration, 1);
    assert_eq!(events[0].function.as_deref(), Some("leaf"));
    assert_eq!(events[0].pass, "toggle");
    assert_eq!(events[0].changed, Some(true));
    assert_eq!(events[0].allocated_bytes, None);
    assert_eq!(events[0].verification, crate::PassVerification::Passed);
    assert!(events[0].error.is_none());
    let formatted = events[0].to_string();
    assert!(formatted.contains("function=\"leaf\""));
    assert!(formatted.contains("pass=\"toggle\""));
    assert!(formatted.contains("changed=true verification=passed elapsed_ns="));
    assert!(!formatted.contains("allocated_bytes"));
}

#[test]
fn observer_reports_pass_failures() {
    let mut manager = PassManager::new();
    manager.add_function_pass(FailingPass);
    let mut events = Vec::new();
    let result = manager.run_with_observer(
        &mut Module {
            functions: vec![leaf()],
        },
        record_events(&mut events),
    );
    assert!(result.is_err());
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].pass, "failing");
    assert_eq!(events[0].changed, None);
    assert_eq!(events[0].verification, crate::PassVerification::NotRun);
    assert_eq!(events[0].error.as_deref(), Some("boom"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "The optimization pass keeps one worklist transfer and its dependent state updates in a single ordered operation."
)]
fn conservative_guards_and_manager_edges_are_exercised() {
    let mut invalid = leaf();
    invalid.blocks[0].ops.push(Op {
        results: vec![(ValueId(0), Ty::Word)],
        kind: OpKind::Move { value: ValueId(0) },
        loc: None,
    });
    assert!(
        Module {
            functions: vec![invalid]
        }
        .verify()
        .is_err()
    );
    let mut zero = PassManager::with_options(PassManagerOptions {
        max_iterations: 0,
        verify_after_each_pass: true,
    });
    let report = zero
        .run(&mut Module {
            functions: vec![leaf()],
        })
        .fixture();
    assert_eq!(report.iterations, 0);
    assert!(!report.hit_iteration_limit);
    let mut guarded = leaf();
    guarded.blocks[0].ops.push(Op {
        results: vec![],
        kind: OpKind::MakeClosure {
            entry: ValueId(0),
            captures: vec![],
        },
        loc: None,
    });
    let mut pass = InlineDirectCalls::default();
    assert!(!pass.run(&mut guarded, &Module::default()).fixture());
    let mut caller_function = caller();
    caller_function.blocks[0].ops[0].kind = OpKind::Move { value: ValueId(0) };
    assert!(
        !pass
            .run(
                &mut caller_function,
                &Module {
                    functions: vec![leaf()]
                }
            )
            .fixture()
    );
    caller_function.blocks[0].ops[0].kind = OpKind::Const {
        result: ConstantIndex(0),
    };
    caller_function.constants[0] = Constant::Nil;
    assert!(
        !pass
            .run(
                &mut caller_function,
                &Module {
                    functions: vec![leaf()]
                }
            )
            .fixture()
    );
    let mut non_return = leaf();
    non_return.blocks[0].terminator = Terminator::Unreachable;
    assert!(
        !pass
            .run(
                &mut caller(),
                &Module {
                    functions: vec![non_return]
                }
            )
            .fixture()
    );
    let mut bad_arity = caller();
    if let OpKind::Call { args, .. } = &mut bad_arity.blocks[0].ops[1].kind {
        args.clear();
    }
    assert!(
        !pass
            .run(
                &mut bad_arity,
                &Module {
                    functions: vec![leaf()]
                }
            )
            .fixture()
    );
    let mut bad_return = leaf();
    bad_return.blocks[0].terminator = Terminator::Return {
        values: vec![ValueId(99)],
    };
    assert!(
        !pass
            .run(
                &mut caller(),
                &Module {
                    functions: vec![bad_return]
                }
            )
            .fixture()
    );
}

#[test]
fn pass_event_display_includes_rollback_allocation_and_error_details() {
    let event = crate::PassEvent {
        iteration: 2,
        function: None,
        pass: "sccp".to_owned(),
        changed: None,
        verification: crate::PassVerification::RolledBack("verifier rejected output".to_owned()),
        elapsed: std::time::Duration::from_nanos(7),
        allocated_bytes: Some(64),
        error: Some("verifier rejected output".to_owned()),
    };

    assert_eq!(
        event.to_string(),
        concat!(
            "ncl-opt iteration=2 function=- pass=\"sccp\" changed=failed ",
            "verification=rolled-back elapsed_ns=7 allocated_bytes=64 ",
            "error=\"verifier rejected output\""
        )
    );
}
