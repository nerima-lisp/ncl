#![expect(
    clippy::unwrap_used,
    reason = "Tests assert on ownership coverage failures."
)]

//! Ownership coverage gate: every Phase-1 `ncl-conditions` symbol is
//! registered.

#[test]
fn registers_every_owned_symbol() {
    let runtime = ncl_object::Runtime::new().unwrap();
    let mut ctx = ncl_object::ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_ownership::assert_crate_coverage_from_table(
        &runtime,
        &mut ctx,
        include_str!("../ownership.tsv"),
        "ncl-conditions",
    )
    .unwrap();
}
