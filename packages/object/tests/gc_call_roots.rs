//! Regressions for arguments held across allocations by call boundaries.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError,
    Parameter, ParameterType, Runtime, ThreadContext, Word, make_string, string_length,
    with_rooted_slice,
};

fn allocate_then_read(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &['x'])?;
    let argument = args.required(0)?;
    string_length(ctx, argument)?;
    Ok(argument)
}

fn stressed() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    Ok((runtime, ctx))
}

#[test]
fn nested_evaluation_builtin_reads_current_arguments() -> Result<(), ObjectError> {
    const PARAMETERS: &[Parameter] = &[Parameter {
        name: BuiltinName::new("VALUE"),
        ty: ParameterType::Any,
    }];
    let (runtime, mut ctx) = stressed()?;
    let function = runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("NESTED")),
        BuiltinImplementation {
            nested_evaluation: true,
            ..BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::new(PARAMETERS, &[], None, &[], false),
                    convention: BuiltinConvention::Direct(Arity::exact(1)),
                },
                allocate_then_read,
            )
        },
    )?;
    let argument = make_string(&mut ctx, &runtime, &['a', 'b', 'c'])?;
    let argument = HeapRootedWord::new(&ctx, argument)?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);
    let result = runtime.call_builtin(&mut ctx, function, &[argument.get()]);
    ctx.set_gc_stress(false);

    assert_eq!(result, Ok(argument.get()));
    Ok(())
}

#[test]
fn rooted_slice_cells_follow_a_moving_collection() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = stressed()?;
    let value = make_string(&mut ctx, &runtime, &['a', 'b', 'c'])?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    with_rooted_slice(&mut ctx, &[value], |ctx, cells| {
        let cell = cells.first().ok_or(ObjectError::Layout)?;
        // Callee-saved registers stay conservative roots, so the old address is
        // kept complemented to avoid pinning its page.
        let before = std::hint::black_box(!cell.get().bits());
        ctx.collect(true)?;
        assert_ne!(!cell.get().bits(), before);
        assert_eq!(string_length(ctx, cell.get())?, 3);
        Ok(())
    })
}
