use ncl_object::{ObjectError, Runtime, SetfExpansion, ThreadContext, Word};

pub(super) fn readtable_case_place(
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
        "READTABLE-CASE",
        "NCL-EXT::READTABLE-CASE-SET",
    )
}
