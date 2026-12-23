//! Temporary diagnosis probe; this branch is never merged.
#![allow(
    missing_docs,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::restriction
)]

use ncl_codegen::{
    AbiError, AllocationTarget, ContextField, RuntimeAbi, RuntimeFunction, allocate,
};
use ncl_compiler_front::{
    Expr, GoTag, LetBinding, Literal, SymbolRef, TagbodyItem, lower_toplevel_for_eval,
};

struct FakeAbi;

impl RuntimeAbi for FakeAbi {
    fn builtin_address(&self, _: ncl_object::BuiltinIdentifier) -> Result<u64, AbiError> {
        Ok(0x1000)
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, AbiError> {
        let layout = ncl_sys::thread_layout();
        let offset = match field {
            ContextField::TlabBump => layout.tlab_bump,
            ContextField::TlabLimit => layout.tlab_limit,
            ContextField::SafepointRequest => layout.safepoint_request,
            ContextField::MultipleValueArea => layout.mv,
            ContextField::Pending => layout.pending,
            ContextField::MultipleValueCount => layout.mv_count,
            ContextField::Handler => layout.handler,
            ContextField::Cleanup => layout.cleanup,
            ContextField::Catch => layout.catch,
            ContextField::RuntimeErrorFlags => layout.runtime_error_flags,
        };
        i32::try_from(offset).map_err(|_| AbiError::UnsupportedContextField(field))
    }

    fn runtime_address(&self, _: RuntimeFunction) -> Result<u64, AbiError> {
        Ok(0x1000)
    }
}

#[test]
fn dump_tagbody_lowering() {
    let name = |n: &str| SymbolRef::interned("COMMON-LISP-USER", n);
    let fixnum = |v: i64| Expr::Constant(Literal::fixnum(v));
    let form = Expr::Let {
        sequential: false,
        bindings: vec![
            LetBinding {
                name: name("B"),
                value: Some(fixnum(22)),
            },
            LetBinding {
                name: name("C"),
                value: Some(fixnum(5)),
            },
        ],
        declarations: Vec::new(),
        body: vec![
            Expr::Tagbody(vec![
                TagbodyItem::Tag(GoTag::Symbol(name("T3"))),
                TagbodyItem::Form(Expr::Setq(vec![(name("C"), fixnum(42))])),
            ]),
            Expr::Variable(name("B")),
        ],
    };
    let function = lower_toplevel_for_eval(&form).expect("lowering").entry;
    println!("{function:#?}");
    let allocation = allocate(&function, AllocationTarget::AArch64);
    println!(
        "spill_words={} outgoing_base={}",
        allocation.spill_words, allocation.outgoing_base
    );
    for interval in &allocation.intervals {
        println!("{interval:?} {:?}", allocation.location(interval.value));
    }
    let compiled =
        ncl_codegen::compile_function_aarch64_preserving_multiple_values(&function, &FakeAbi)
            .expect("compile");
    let words = compiled
        .code
        .chunks_exact(4)
        .map(|chunk| {
            format!(
                "{:02x}{:02x}{:02x}{:02x}",
                chunk[3], chunk[2], chunk[1], chunk[0]
            )
        })
        .collect::<Vec<_>>();
    println!(
        "frame_size={} code={}",
        compiled.frame_size,
        words.join(" ")
    );
    panic!("probe: the dump above is the result");
}
