use super::Aarch64FixtureAbi;
use crate::compile_function_aarch64;
use ncl_ir::{BlockId, Constant, FunctionBuilder, FunctionId, HandlerKind, HandlerRegion};
use ncl_ir::{HandlerRegionId, OpKind, Terminator, Ty};

#[test]
fn catch_dispatch_does_not_use_the_platform_register() {
    let mut builder = FunctionBuilder::new(FunctionId(95), "catch", Vec::new(), vec![Ty::Word]);
    let tag = builder.add_constant(Constant::T);
    let tag = builder
        .push_op(OpKind::Const { result: tag }, &[Ty::Word])
        .unwrap()[0];
    let region = HandlerRegionId(0);
    builder
        .push_op(OpKind::EnterHandler { region }, &[])
        .unwrap();
    let value = builder
        .push_op(
            OpKind::Builtin {
                name: "car".into(),
                args: vec![tag],
                specialization: None,
                specialization_disabled: true,
            },
            &[Ty::Word],
        )
        .unwrap()[0];
    builder
        .push_op(OpKind::LeaveHandler { region }, &[])
        .unwrap();
    builder
        .terminate(Terminator::Return {
            values: vec![value],
        })
        .unwrap();
    let caught = builder.fresh_value();
    let handler = builder.create_block(vec![(Ty::Word, caught)]);
    builder
        .terminate(Terminator::Return {
            values: vec![caught],
        })
        .unwrap();
    builder.add_handler_region(HandlerRegion {
        id: region,
        kind: HandlerKind::Catch,
        protected: vec![BlockId(0)],
        handler,
        cleanup: None,
        catch_tag: Some(tag),
        binding_targets: Vec::new(),
        depth: 0,
        parent: None,
    });
    let compiled =
        compile_function_aarch64(&builder.finish(), &Aarch64FixtureAbi::default()).unwrap();
    let decoded = ncl_disasm::decode(ncl_disasm::Architecture::Aarch64, &compiled.code, 0).unwrap();
    assert!(
        decoded
            .iter()
            .any(|item| item.text.starts_with("subs sp, x17, "))
    );
    let reserved = decoded
        .iter()
        .filter(|item| item.text.contains("x18") || item.text.contains("w18"))
        .map(|item| item.text.as_str())
        .collect::<Vec<_>>();
    assert!(reserved.is_empty(), "{reserved:?}");
}
