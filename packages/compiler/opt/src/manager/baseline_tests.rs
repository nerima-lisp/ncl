use super::*;
use crate::PassVerification;
use std::sync::{Arc, Mutex};

#[derive(Debug)]
struct SilentlyInvalidatingPass;

impl FunctionPass for SilentlyInvalidatingPass {
    fn name(&self) -> &'static str {
        "silently-invalidating"
    }

    fn run(&mut self, function: &mut Function, module: &Module) -> PassResult {
        InvalidatingPass.run(function, module)?;
        Ok(false)
    }
}

#[derive(Debug)]
struct NameRecordingPass {
    seen: Arc<Mutex<Vec<Vec<String>>>>,
}

impl FunctionPass for NameRecordingPass {
    fn name(&self) -> &'static str {
        "name-recording"
    }

    fn run(&mut self, _function: &mut Function, module: &Module) -> PassResult {
        let names = module.functions.iter().map(|other| other.name.clone());
        self.seen.lock().fixture().push(names.collect());
        Ok(false)
    }
}

fn single_iteration(verify_after_each_pass: bool) -> PassManager {
    PassManager::with_options(PassManagerOptions {
        max_iterations: 1,
        verify_after_each_pass,
    })
}

fn named(name: &str) -> Function {
    let mut function = leaf();
    function.name = name.into();
    function
}

#[test]
fn change_reported_as_unchanged_is_still_verified() {
    let original = Module {
        functions: vec![named("first"), named("second")],
    };
    let mut module = original.clone();
    let mut manager = single_iteration(true);
    manager.add_function_pass(TogglePass { changed: false });
    manager.add_function_pass(SilentlyInvalidatingPass);

    let error = manager.run(&mut module).err();

    assert!(error.is_some_and(|error| {
        error.pass == "silently-invalidating"
            && error.message.starts_with("function first: ")
            && error.message.contains("DuplicateValue")
    }));
    assert_eq!(module, original);
}

#[test]
fn invalid_function_the_pass_did_not_touch_fails_verification() {
    let mut invalid = named("invalid");
    InvalidatingPass
        .run(&mut invalid, &Module::default())
        .fixture();
    let mut module = Module {
        functions: vec![named("valid"), invalid],
    };
    let expected = module.verify().err();
    let mut manager = single_iteration(true);
    manager.add_function_pass(TogglePass { changed: false });
    let mut events = Vec::new();

    let error = manager
        .run_with_observer(&mut module, record_events(&mut events))
        .err();

    assert!(
        expected
            .as_deref()
            .is_some_and(|message| message.starts_with("function invalid: "))
    );
    assert_eq!(error.map(|error| error.message), expected);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].function.as_deref(), Some("valid"));
    assert!(matches!(
        events[0].verification,
        PassVerification::Failed(_)
    ));
}

#[test]
fn verification_names_the_first_invalid_function_in_module_order() {
    let mut functions = vec![named("valid"), named("early"), named("late")];
    for function in functions.iter_mut().skip(1) {
        InvalidatingPass.run(function, &Module::default()).fixture();
    }
    let mut manager = single_iteration(true);
    manager.add_function_pass(TogglePass { changed: false });

    let error = manager.run(&mut Module { functions }).err();

    assert!(error.is_some_and(|error| error.message.starts_with("function early: ")));
}

#[test]
fn rollback_returns_to_the_output_of_the_previous_accepted_pass() {
    let mut manager = single_iteration(true);
    manager.add_function_pass(RenamingPass);
    manager.add_function_pass(ProvenanceInvalidatingPass {
        fail_after_invalidation: false,
    });
    let mut module = Module {
        functions: vec![address_leaf(), address_leaf()],
    };
    let mut expected = address_leaf();
    expected.name.push_str("-renamed");

    manager.run(&mut module).fixture();

    assert_eq!(module.functions, vec![expected.clone(), expected]);
}

#[test]
fn passes_see_every_change_accepted_so_far() {
    let seen = Arc::default();
    let mut manager = single_iteration(true);
    manager.add_function_pass(RenamingPass);
    manager.add_function_pass(NameRecordingPass {
        seen: Arc::clone(&seen),
    });
    let mut module = Module {
        functions: vec![named("a"), named("b")],
    };

    manager.run(&mut module).fixture();

    let expected = vec!["a-renamed".to_owned(), "b-renamed".to_owned()];
    assert_eq!(*seen.lock().fixture(), vec![expected.clone(), expected]);
}
