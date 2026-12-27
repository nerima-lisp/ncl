use super::standard_io_syntax_tests::standard_io_reserve_heap_cells;
use super::*;

#[test]
fn compiler_macro_expansion_propagates_heap_exhaustion() -> Result<(), ObjectError> {
    let mut failures = 0;
    for released in [
        0, 3, 6, 9, 12, 16, 24, 32, 48, 64, 80, 96, 128, 160, 192, 256, 4096, 8192,
    ] {
        let runtime = Runtime::with_config(ncl_sys::HeapConfig {
            dynamic_space_size: 64 * 1024 * 1024,
            ..ncl_sys::HeapConfig::default()
        })?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime, &mut ctx)?;
        let operator = symbol(&mut ctx, &runtime, "DEFINE-COMPILER-MACRO")?;
        let name = symbol(&mut ctx, &runtime, "CAPACITY-COMPILER-MACRO")?;
        let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
        let form_name = symbol(&mut ctx, &runtime, "WHOLE-FORM")?;
        let environment = symbol(&mut ctx, &runtime, "&ENVIRONMENT")?;
        let env_name = symbol(&mut ctx, &runtime, "ENV")?;
        let arg = symbol(&mut ctx, &runtime, "ARG")?;
        let pattern = list(
            &mut ctx,
            &runtime,
            &[whole, form_name, arg, environment, env_name],
        )?;
        let form = list(&mut ctx, &runtime, &[operator, name, pattern, arg])?;
        let mut roots = vec![Word::NIL; 16_384];
        roots[0] = form;
        let mut prepared = false;
        let result = ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
            standard_io_reserve_heap_cells(ctx, &runtime, roots, 1, released)?;
            prepared = true;
            let words = [roots[0]];
            let callback =
                callback_for("DEFINE-COMPILER-MACRO").ok_or(ObjectError::UndefinedFunction)?;
            callback(
                ctx,
                &runtime,
                &ncl_object::BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new(),
            )
        });
        assert!(
            prepared,
            "heap reservation failed for {released} cells: {result:?}"
        );
        match result {
            Err(ObjectError::Storage(_)) => failures += 1,
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    assert!(
        failures > 0,
        "at least one allocation failure must propagate"
    );
    Ok(())
}

#[test]
fn condition_report_expansion_propagates_heap_exhaustion() -> Result<(), ObjectError> {
    let mut failures = 0;
    for released in [0, 6, 12, 24, 48, 96, 160, 256] {
        let runtime = Runtime::with_config(ncl_sys::HeapConfig {
            dynamic_space_size: 64 * 1024 * 1024,
            ..ncl_sys::HeapConfig::default()
        })?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime, &mut ctx)?;
        let operator = symbol(&mut ctx, &runtime, "DEFINE-CONDITION")?;
        let name = symbol(&mut ctx, &runtime, "CAPACITY-CONDITION")?;
        let report = symbol(&mut ctx, &runtime, "KEYWORD::REPORT")?;
        let reporter = symbol(&mut ctx, &runtime, "CAPACITY-REPORTER")?;
        let option = list(&mut ctx, &runtime, &[report, reporter])?;
        let form = list(
            &mut ctx,
            &runtime,
            &[operator, name, Word::NIL, Word::NIL, option],
        )?;
        let mut roots = vec![Word::NIL; 16_384];
        roots[0] = form;
        let mut prepared = false;
        let result = ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
            standard_io_reserve_heap_cells(ctx, &runtime, roots, 1, released)?;
            prepared = true;
            let words = [roots[0]];
            let callback =
                callback_for("DEFINE-CONDITION").ok_or(ObjectError::UndefinedFunction)?;
            callback(
                ctx,
                &runtime,
                &ncl_object::BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new(),
            )
        });
        assert!(
            prepared,
            "heap reservation failed for {released} cells: {result:?}"
        );
        match result {
            Err(ObjectError::Storage(_)) => failures += 1,
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    assert!(
        failures > 0,
        "at least one allocation failure must propagate"
    );
    Ok(())
}
