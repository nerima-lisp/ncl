use super::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, gc_args, gc_compat,
};

#[test]
fn compatibility_callback_collects_exactly_once_and_propagates_errors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let input = [Word::fixnum(1), Word::fixnum(2)];
    let args = BuiltinArgs::new(&input);
    assert_eq!(gc_args(&args)?, input);
    let before = ctx.thread_access().heap_epoch();
    let result = gc_compat(&mut ctx, &runtime, &args, &mut MultipleValues::new())?;
    assert_eq!(result, Word::NIL);
    assert_eq!(ctx.thread_access().heap_epoch(), before + 1);
    let mut unregistered = ThreadContext::new();
    assert!(
        gc_compat(
            &mut unregistered,
            &runtime,
            &args,
            &mut MultipleValues::new()
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn compatibility_registration_rejects_an_unregistered_context() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert!(super::register_gc_compat(&mut ctx, &runtime).is_err());
    Ok(())
}

#[test]
fn registration_rejects_missing_gc_counter_symbols() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert_eq!(
        super::register_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::Layout)
    );
    assert!(runtime.find_package(&ctx, "NCL-GC").is_some());
    Ok(())
}

#[test]
fn registration_propagates_locked_gc_package_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "NCL-GC")?;
    super::Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        super::register_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}

#[test]
fn registration_reports_missing_second_counter_after_exporting_first() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = super::Package::from_word(runtime.ensure_package(&mut ctx, "NCL-GC")?);
    let (first, _) = package.intern(&mut ctx, &runtime, "BYTES-CONSED-SINCE-GC")?;
    assert_eq!(
        super::register_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::Layout)
    );
    let name = ncl_object::symbol_name(&ctx, first)?;
    assert_eq!(
        package.find_symbol(&mut ctx, name)?,
        Some((first, ncl_object::FindStatus::External))
    );
    Ok(())
}

#[test]
fn registration_rejects_missing_gc_compatibility_symbol() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = super::Package::from_word(runtime.ensure_package(&mut ctx, "NCL-GC")?);
    for name in ["BYTES-CONSED-SINCE-GC", "GC-COUNT"] {
        package.intern(&mut ctx, &runtime, name)?;
    }
    assert_eq!(
        super::register_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::Unsupported)
    );
    Ok(())
}

#[test]
fn registration_reports_locked_compatibility_target() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let source = super::Package::from_word(runtime.ensure_package(&mut ctx, "NCL-GC")?);
    for name in ["BYTES-CONSED-SINCE-GC", "GC-COUNT", "*AFTER-GC-HOOKS*"] {
        source.intern(&mut ctx, &runtime, name)?;
    }
    let target = super::Package::from_word(runtime.ensure_package(&mut ctx, "SB-EXT")?);
    target.set_locked(&mut ctx, true)?;
    assert_eq!(
        super::register_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}

#[test]
fn compatibility_registration_reports_locked_user_package() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP-USER")?;
    super::Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        super::register_gc_compat(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}

#[test]
fn compatibility_registration_reports_locked_builtin_package() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "NCL-EXT")?;
    super::Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        super::register_gc_compat(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}

#[test]
fn full_registration_propagates_locked_gc_package() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_object::register(&mut ctx, &runtime)?;
    super::super::register(&runtime, &mut ctx)?;
    let package = runtime.ensure_package(&mut ctx, "NCL-GC")?;
    super::Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        super::register_with_gc_sb_ext_symbols(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}
