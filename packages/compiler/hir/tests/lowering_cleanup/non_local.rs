use super::*;

pub fn assert_cleanup_flow(function: &ncl_ir::Function) -> TestResult<()> {
    let region = function
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::UnwindProtect)
        .ok_or_else(|| std::io::Error::other("UNWIND-PROTECT region is missing"))?;
    let (cleanup_block_id, cleanup_position) =
        named_call_position(function, "COMMON-LISP-USER", "CLEANUP", true)
            .ok_or_else(|| std::io::Error::other("non-local cleanup call is missing"))?;
    assert!(region.protected.contains(&cleanup_block_id));
    assert_ne!(Some(cleanup_block_id), region.cleanup);
    let cleanup_block = function
        .blocks
        .iter()
        .find(|block| block.id == cleanup_block_id)
        .ok_or_else(|| std::io::Error::other("non-local cleanup block is missing"))?;
    let capture_position =
        named_call_position(function, "NCL-EXT", "CAPTURE-MULTIPLE-VALUES", false)
            .filter(|(block_id, _)| *block_id == cleanup_block.id)
            .map(|(_, position)| position)
            .ok_or_else(|| std::io::Error::other("non-local exit values are not captured"))?;
    let capture = &cleanup_block.ops[capture_position];
    let OpKind::CallClosure {
        args: capture_args, ..
    } = &capture.kind
    else {
        return Err(std::io::Error::other("non-local value capture call is invalid").into());
    };
    let exit_value = *capture_args
        .get(1)
        .ok_or_else(|| std::io::Error::other("non-local exit value is missing"))?;
    assert_eq!(
        constant_for_value(function, exit_value),
        Some(&Constant::Fixnum(23))
    );
    let captured_values = capture
        .results
        .first()
        .map(|(value, _)| *value)
        .ok_or_else(|| std::io::Error::other("captured exit values are missing"))?;
    assert!(capture_position < cleanup_position);
    let cleanup_result = cleanup_block.ops[cleanup_position]
        .results
        .first()
        .map(|(value, _)| *value)
        .ok_or_else(|| std::io::Error::other("cleanup call result is missing"))?;
    assert!(cleanup_block.ops.iter().enumerate().any(|(position, operation)| {
        position > cleanup_position
            && matches!(&operation.kind, OpKind::LeaveHandler { region: id } if *id == region.id)
    }));
    let MirTerminator::Jump { target, args } = &cleanup_block.terminator else {
        return Err(std::io::Error::other("non-local transfer after cleanup is missing").into());
    };
    assert_eq!(args.first(), Some(&captured_values));
    assert_ne!(args.first(), Some(&cleanup_result));
    let destination = function
        .blocks
        .iter()
        .find(|block| block.id == *target)
        .ok_or_else(|| std::io::Error::other("non-local transfer target is missing"))?;
    let values_parameter = destination
        .params
        .first()
        .map(|parameter| parameter.value)
        .ok_or_else(|| std::io::Error::other("non-local transfer value parameter is missing"))?;
    let restore_position = named_call_position(function, "COMMON-LISP", "VALUES-LIST", true)
        .filter(|(block_id, _)| *block_id == destination.id)
        .map(|(_, position)| position)
        .ok_or_else(|| std::io::Error::other("transferred values are not restored"))?;
    let restore = &destination.ops[restore_position];
    let OpKind::CallClosure {
        args: restore_args, ..
    } = &restore.kind
    else {
        return Err(std::io::Error::other("transferred value restoration call is invalid").into());
    };
    assert_eq!(restore_args.get(1), Some(&values_parameter));
    let restored_value = restore
        .results
        .first()
        .map(|(value, _)| *value)
        .ok_or_else(|| std::io::Error::other("transferred value result is missing"))?;
    assert!(matches!(
        &destination.terminator,
        MirTerminator::Return { values } if values.first() == Some(&restored_value)
    ));
    Ok(())
}
