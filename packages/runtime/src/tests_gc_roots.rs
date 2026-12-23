//! Regression for the code object held while its function object is made.

use std::collections::{BTreeMap, HashMap};

use ncl_object::{Function, Word, function_code};

use super::*;

#[test]
fn published_function_and_its_root_name_the_same_code_object() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let expr = runtime.expand_form(Word::fixnum(1))?;
    let lowered = lower_toplevel_for_eval(&expr)?;
    let compiled = runtime.compile_native(&lowered.entry, None)?;

    runtime
        .context
        .thread_access()
        .set_conservative_scan_for_test(false);
    runtime.context.set_strict_forwarding(true);
    runtime.context.set_gc_stress(true);
    let made = runtime.make_function_object(
        &lowered.entry,
        &compiled,
        &BTreeMap::new(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    );
    runtime.context.set_gc_stress(false);

    let (function, code) = made?;
    let stored = function_code(&runtime.context, Function::from_word(function.get()))?;
    assert_eq!(stored.as_word(), code.get());
    Ok(())
}
