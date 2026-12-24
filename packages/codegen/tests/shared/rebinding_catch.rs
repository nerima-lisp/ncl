//! A non-local exit into a catch that rebinds variables, on either target.

use super::*;

extern "C" fn throw(ctx: &mut Thread, tag: u64, payload: u64) -> u64 {
    ctx.set_multiple_value_area(&[Word::from_bits(tag), Word::from_bits(payload)]);
    ctx.set_pending(true);
    Word::NIL.bits()
}

const extern "C" fn enter_region(_ctx: &mut Thread, _region: u64, _depth: u64, _tag: u64) -> u64 {
    Word::NIL.bits()
}

const extern "C" fn finish_exit(ctx: &mut Thread, _region: u64) -> u64 {
    ctx.set_pending(false);
    Word::NIL.bits()
}

struct ThrowingAbi;

impl RuntimeAbi for ThrowingAbi {
    fn builtin_address(
        &self,
        identifier: ncl_object::BuiltinIdentifier,
    ) -> Result<u64, ncl_codegen::AbiError> {
        if identifier.name.as_str() == "throw-in-test" {
            Ok(throw as *const () as usize as u64)
        } else {
            BuiltinAbi.builtin_address(identifier)
        }
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, ncl_codegen::AbiError> {
        BuiltinAbi.field_offset(field)
    }

    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, ncl_codegen::AbiError> {
        match function {
            RuntimeFunction::EnterCatch => Ok(enter_region as *const () as usize as u64),
            RuntimeFunction::LeaveCatch => Ok(finish_exit as *const () as usize as u64),
            _ => BuiltinAbi.runtime_address(function),
        }
    }
}

/// Throws 29 past three variables holding 1, 2 and 3, and returns what the
/// handler receives: the payload, then the variables from last to first.
pub fn throw_past_three_variables(
    compile: impl Fn(&ncl_ir::Function, &dyn RuntimeAbi) -> ncl_codegen::CompiledFunction,
) -> Vec<Word> {
    let region = ncl_ir::HandlerRegionId(0);
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(311),
        "rebinding-catch",
        Vec::new(),
        vec![Ty::Word; 4],
    );
    let tag = fixnum_word(&mut builder, 17);
    let variables = [1, 2, 3].map(|value| fixnum_word(&mut builder, value));
    builder
        .push_op(OpKind::EnterHandler { region }, &[])
        .expect("enter catch");
    let payload = fixnum_word(&mut builder, 29);
    builder
        .push_op(
            OpKind::Builtin {
                name: "throw-in-test".into(),
                args: vec![tag, payload],
                specialization: None,
                specialization_disabled: false,
            },
            &[Ty::Word],
        )
        .expect("throw");
    builder
        .push_op(OpKind::LeaveHandler { region }, &[])
        .expect("leave catch");
    builder
        .terminate(Terminator::Return {
            values: vec![tag; 4],
        })
        .expect("normal return");

    let params = [(); 4].map(|()| builder.fresh_value());
    let handler = builder.create_block(params.map(|param| (Ty::Word, param)).to_vec());
    builder
        .push_op(OpKind::LeaveHandler { region }, &[])
        .expect("finish exit");
    builder
        .terminate(Terminator::Return {
            values: params.to_vec(),
        })
        .expect("handler return");
    let [first, second, third] = variables;
    builder.add_handler_region(ncl_ir::HandlerRegion {
        id: region,
        kind: ncl_ir::HandlerKind::Catch,
        protected: vec![ncl_ir::BlockId(0)],
        handler,
        cleanup: None,
        catch_tag: Some(tag),
        binding_targets: vec![third, second, first],
        depth: 0,
        parent: None,
    });

    let compiled = compile(&builder.finish(), &ThrowingAbi);
    let mut code = alloc_code(compiled.code.len()).expect("code allocation");
    write_code(&mut code, 0, &compiled.code).expect("code write");
    publish_code(&mut code).expect("code publication");
    let mut thread = Thread::new();
    let (_, count) = invoke_entry(
        &code,
        compiled.entry_offset as usize,
        &raw mut thread,
        0,
        [0; 4],
        0,
    );
    assert_eq!(count, 4);
    assert!(!thread.pending());
    thread.multiple_values().iter().take(4).copied().collect()
}
