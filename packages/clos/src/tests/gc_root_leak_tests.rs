//! Regressions for values held across an allocation without a root.
//!
//! The conservative stack scan is off so that only registered roots keep a
//! value current while every allocation collects.

use super::*;
use crate::initialization::builtin_descriptors;
use ncl_object::HeapRootedWord;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    Ok((runtime, ctx))
}

fn with_precise_stress<T>(ctx: &mut ThreadContext, f: impl FnOnce(&mut ThreadContext) -> T) -> T {
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let result = f(ctx);
    ctx.set_gc_stress(false);
    ctx.thread_access().set_conservative_scan_for_test(true);
    result
}

fn symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    HeapRootedWord::new(ctx, symbol)
}

fn list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    elements: &[&HeapRootedWord],
) -> Result<HeapRootedWord, ObjectError> {
    let result = HeapRootedWord::new(ctx, Word::NIL)?;
    for element in elements.iter().rev() {
        result.set(ncl_object::make_cons(
            ctx,
            runtime,
            element.get(),
            result.get(),
        )?);
    }
    Ok(result)
}

/// `((value FIRST) (value SECOND))`
fn specializers(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: &str,
    second: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let variable = symbol(ctx, runtime, "VALUE")?;
    let first = symbol(ctx, runtime, first)?;
    let second = symbol(ctx, runtime, second)?;
    let first = list(ctx, runtime, &[&variable, &first])?;
    let second = list(ctx, runtime, &[&variable, &second])?;
    list(ctx, runtime, &[&first, &second])
}

#[test]
fn dispatch_matching_rereads_specializers_after_class_lookup() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let specializers = specializers(&mut ctx, &runtime, "INTEGER", "INTEGER")?;
    let matched = with_precise_stress(&mut ctx, |ctx| {
        dispatch_method_match(
            ctx,
            &runtime,
            specializers.get(),
            &[Word::fixnum(1), Word::fixnum(2)],
        )
    })?;
    assert_eq!(matched.map(|specificity| specificity.len()), Some(2));
    Ok(())
}

#[test]
fn specializer_comparison_rereads_specializers_after_class_lookup() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let left = specializers(&mut ctx, &runtime, "INTEGER", "SYMBOL")?;
    let right = specializers(&mut ctx, &runtime, "INTEGER", "SYMBOL")?;
    let equal = with_precise_stress(&mut ctx, |ctx| {
        method_specializers_equal(ctx, &runtime, left.get(), right.get())
    })?;
    assert!(equal);
    Ok(())
}

#[test]
fn find_method_matching_rereads_values_after_class_lookup() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let stored = specializers(&mut ctx, &runtime, "INTEGER", "SYMBOL")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let symbol_class = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let matched = with_precise_stress(&mut ctx, |ctx| {
        specializers_match(
            ctx,
            &runtime,
            stored.get(),
            &[integer.get(), symbol_class.get()],
        )
    })?;
    assert!(matched);
    Ok(())
}

#[test]
fn specializer_comparisons_reject_differing_specializers() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let pair = specializers(&mut ctx, &runtime, "INTEGER", "SYMBOL")?;
    let single = HeapRootedWord::new(&ctx, ncl_object::cdr(&ctx, pair.get())?)?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let variable = symbol(&mut ctx, &runtime, "VALUE")?;
    let eql = symbol(&mut ctx, &runtime, "EQL")?;
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1))?;
    let eql_form = list(&mut ctx, &runtime, &[&eql, &one])?;
    let eql_parameter = list(&mut ctx, &runtime, &[&variable, &eql_form])?;
    let eql_list = list(&mut ctx, &runtime, &[&eql_parameter])?;

    let shorter = specializers_match(&mut ctx, &runtime, pair.get(), &[integer.get()])?;
    assert!(!shorter);
    let count = method_specializers_equal(&mut ctx, &runtime, pair.get(), single.get())?;
    assert!(!count);
    let kind = method_specializers_equal(&mut ctx, &runtime, eql_list.get(), single.get())?;
    assert!(!kind);
    Ok(())
}

#[test]
fn dispatch_matching_rejects_malformed_specializers() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let variable = symbol(&mut ctx, &runtime, "VALUE")?;
    let unknown = symbol(&mut ctx, &runtime, "NO-SUCH-SPECIALIZER-CLASS")?;
    let one = HeapRootedWord::new(&ctx, Word::fixnum(1))?;
    let atom_entry = list(&mut ctx, &runtime, &[&one])?;
    let short = list(&mut ctx, &runtime, &[&variable])?;
    let short_entry = list(&mut ctx, &runtime, &[&short])?;
    let numbered = list(&mut ctx, &runtime, &[&variable, &one])?;
    let numbered_entry = list(&mut ctx, &runtime, &[&numbered])?;
    let missing = list(&mut ctx, &runtime, &[&variable, &unknown])?;
    let missing_entry = list(&mut ctx, &runtime, &[&missing])?;
    let eql = symbol(&mut ctx, &runtime, "EQL")?;
    let dotted = ncl_object::make_cons(&mut ctx, &runtime, eql.get(), one.get())?;
    let dotted = HeapRootedWord::new(&ctx, dotted)?;
    let dotted_parameter = list(&mut ctx, &runtime, &[&variable, &dotted])?;
    let dotted_entry = list(&mut ctx, &runtime, &[&dotted_parameter])?;
    let headless = list(&mut ctx, &runtime, &[&one])?;
    let headless_parameter = list(&mut ctx, &runtime, &[&variable, &headless])?;
    let headless_entry = list(&mut ctx, &runtime, &[&headless_parameter])?;

    for specializers in [
        one.get(),
        atom_entry.get(),
        short_entry.get(),
        numbered_entry.get(),
        missing_entry.get(),
        dotted_entry.get(),
        headless_entry.get(),
    ] {
        let outcome = dispatch_method_match(&mut ctx, &runtime, specializers, &[Word::fixnum(1)]);
        assert!(outcome.is_err());
    }
    let surplus = dispatch_method_match(&mut ctx, &runtime, short_entry.get(), &[])?;
    assert!(surplus.is_none());

    let name = ncl_object::symbol_name(&ctx, variable.get())?;
    let uninterned = ncl_object::make_symbol(&mut ctx, &runtime, name)?;
    assert!(method_combination_kind(&ctx, uninterned).is_err());
    Ok(())
}

static RECEIVED_INITARG_LENGTH: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn record_initarg(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let length = ncl_object::string_length(ctx, args.required(2)?)?;
    RECEIVED_INITARG_LENGTH.store(length, std::sync::atomic::Ordering::Relaxed);
    args.required(0)
}

#[test]
fn make_instance_keeps_initargs_current_while_it_resolves_the_class() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    runtime.register_builtin(
        &mut ctx,
        ncl_object::BuiltinIdentifier::new(
            ncl_object::BuiltinPackage::CommonLisp,
            BuiltinName::new("INITIALIZE-INSTANCE"),
        ),
        ncl_object::BuiltinImplementation::direct(
            ncl_object::Builtin {
                lambda_list: ncl_object::LambdaList::with_rest(
                    &[],
                    ncl_object::Parameter {
                        name: BuiltinName::new("ARGUMENTS"),
                        ty: ncl_object::ParameterType::Any,
                    },
                ),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            record_initarg,
        ),
    )?;
    let class = symbol(&mut ctx, &runtime, "STANDARD-OBJECT")?;
    let key = symbol(&mut ctx, &runtime, "VALUE")?;
    let value = ncl_object::make_string(&mut ctx, &runtime, &['a', 'b', 'c'])?;
    let value = HeapRootedWord::new(&ctx, value)?;
    let make_instance = builtin_descriptors()
        .iter()
        .find(|descriptor| descriptor.name == BuiltinName::new("MAKE-INSTANCE"))
        .ok_or(ObjectError::UndefinedFunction)?
        .callback;
    with_precise_stress(&mut ctx, |ctx| {
        make_instance(
            ctx,
            &runtime,
            &BuiltinArgs::new(&[class.get(), key.get(), value.get()]),
            &mut MultipleValues::new(),
        )
    })?;
    assert_eq!(
        RECEIVED_INITARG_LENGTH.load(std::sync::atomic::Ordering::Relaxed),
        3
    );
    Ok(())
}
