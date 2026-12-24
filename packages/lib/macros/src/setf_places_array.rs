use ncl_object::{ObjectError, Runtime, SetfExpansion, ThreadContext, Word};

pub(super) fn bit_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    super::setter_place(ctx, runtime, args, "BIT", "NCL-EXT::BIT-SET")
}

pub(super) fn fill_pointer_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    if args.len() != 1 {
        return Err(ObjectError::TypeError);
    }
    super::setter_place(
        ctx,
        runtime,
        args,
        "FILL-POINTER",
        "NCL-EXT::FILL-POINTER-SET",
    )
}

pub(super) fn row_major_aref_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    if args.len() != 2 {
        return Err(ObjectError::TypeError);
    }
    super::setter_place(
        ctx,
        runtime,
        args,
        "ROW-MAJOR-AREF",
        "NCL-EXT::ROW-MAJOR-AREF-SET",
    )
}

pub(super) fn aref_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    super::setter_place(ctx, runtime, args, "AREF", "NCL-EXT::AREF-SET")
}

pub(super) fn svref_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    super::setter_place(ctx, runtime, args, "SVREF", "NCL-EXT::SVREF-SET")
}

pub(super) fn sbit_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    super::setter_place(ctx, runtime, args, "SBIT", "NCL-EXT::SBIT-SET")
}
