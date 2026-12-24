//! Frames of generated code as the collector sees them, on either target.

use super::*;

pub fn sys_safepoint(map: &ncl_codegen::SafepointMap) -> ncl_sys::Safepoint {
    ncl_sys::Safepoint {
        pc_offset: map.pc_offset,
        frame_words: map.frame_words,
        slot_words: map.slot_words,
        word_slot_count: map.word_slot_count,
        register_mask: map.register_mask,
        map_flags: map.map_flags,
        slot_bitmap: map.bitmap.clone(),
        register_ids: map.registers.clone(),
    }
}

pub fn register_real_frame_code(
    thread: &Thread,
    code: &ncl_sys::CodePtr,
    compiled: &ncl_codegen::CompiledFunction,
) {
    let mut bytes = Vec::new();
    for map in compiled.safepoint_maps.iter().map(sys_safepoint) {
        bytes.extend_from_slice(&map.pc_offset.to_le_bytes());
        bytes.extend_from_slice(&map.frame_words.to_le_bytes());
        bytes.extend_from_slice(&map.slot_words.to_le_bytes());
        bytes.extend_from_slice(&map.word_slot_count.to_le_bytes());
        bytes.extend_from_slice(&map.register_mask.to_le_bytes());
        bytes.extend_from_slice(&map.map_flags.to_le_bytes());
        bytes.extend_from_slice(&map.slot_bitmap);
        for register in &map.register_ids {
            bytes.extend_from_slice(&register.to_le_bytes());
        }
    }
    let count = compiled.safepoint_maps.len();
    let map = compiled.safepoint_maps.first().expect("safepoint map");
    ncl_sys::register_code(
        thread,
        code,
        ncl_sys::CodeObjectMetadata {
            entry_offset: compiled.entry_offset as usize,
            size: compiled.code.len(),
            frame_words: map.frame_words,
            function_name: "real-function-object-frame".into(),
            source_locations: Vec::new(),
            constant_slots: Vec::new(),
            safepoint_map: ncl_sys::SafepointMap::decode(&bytes, count)
                .expect("decode safepoint map"),
            debug_table: Vec::new(),
        },
    )
    .expect("register code metadata");
}

/// What a collection left in a frame where one slot had changed hands and
/// another still held the word of a dead value.
pub struct ReusedSlots {
    pub old: Word,
    pub forwarded: Word,
    pub returned: Word,
    pub live_slot: Option<Word>,
    pub stale_slot: Option<Word>,
}

struct ReusedSlotFunction {
    ir: ncl_ir::Function,
    dead: ncl_ir::ValueId,
    stale: ncl_ir::ValueId,
    live: ncl_ir::ValueId,
}

fn reused_slot_function() -> ReusedSlotFunction {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(310),
        "reused-slot",
        vec![Param {
            name: "object".into(),
            ty: Ty::Word,
        }],
        vec![Ty::Word],
    );
    let load = |builder: &mut FunctionBuilder| {
        builder
            .push_op(OpKind::LoadArg { index: 0 }, &[Ty::Word])
            .expect("object argument")[0]
    };
    let dead = load(&mut builder);
    let stale = load(&mut builder);
    let number = fixnum_word(&mut builder, 1);
    builder
        .push_op(
            OpKind::Builtin {
                name: "add".into(),
                args: vec![number, number],
                specialization: None,
                specialization_disabled: false,
            },
            &[Ty::Word],
        )
        .expect("call that forces spills");
    builder
        .push_op(
            OpKind::SetMultipleValues {
                values: vec![dead, stale],
            },
            &[],
        )
        .expect("last use");
    let live = load(&mut builder);
    builder.push_op(OpKind::Safepoint, &[]).expect("safepoint");
    builder
        .terminate(Terminator::Return { values: vec![live] })
        .expect("return");
    ReusedSlotFunction {
        ir: builder.finish(),
        dead,
        stale,
        live,
    }
}

/// Collects while a value sits in a slot that a dead value used before.
pub fn collect_with_a_reused_slot(
    target: ncl_codegen::AllocationTarget,
    compile: impl Fn(&ncl_ir::Function) -> ncl_codegen::CompiledFunction,
) -> ReusedSlots {
    let ReusedSlotFunction {
        ir,
        dead,
        stale,
        live,
    } = reused_slot_function();
    let allocation = ncl_codegen::allocate(&ir, target);
    assert_eq!(allocation.location(live), allocation.location(dead));
    let frame_slot = |value| {
        let Some(ncl_codegen::Location::Spill(spill)) = allocation.location(value) else {
            panic!("{value:?} must be spilled");
        };
        usize::try_from(ncl_codegen::FRAME_HEADER_WORDS + spill).expect("frame slot")
    };
    let (live, stale) = (frame_slot(live), frame_slot(stale));
    let compiled = compile(&ir);
    let map = sys_safepoint(compiled.safepoint_maps.last().expect("safepoint map"));
    assert!(ncl_sys::SafepointMap::is_slot_live(&map, live));
    assert!(!ncl_sys::SafepointMap::is_slot_live(&map, stale));

    let _guard = TEST_SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let runtime = ncl_object::Runtime::new().expect("runtime");
    let mut object_context = ncl_object::ThreadContext::new();
    object_context
        .register(&runtime)
        .expect("register object context");
    let code_object = ncl_object::make_code_object(
        &mut object_context,
        &runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .expect("code object");
    let mut function: Box<Word> = Box::new(
        ncl_object::make_simple_fun(
            &mut object_context,
            &runtime,
            0,
            Word::NIL,
            Word::NIL,
            code_object,
        )
        .expect("function object")
        .into(),
    );
    object_context.thread_access().enter_native();
    let mut thread = Thread::new();
    object_context
        .thread_access()
        .register_thread_with(&mut thread)
        .expect("register generated thread");
    let _root = ncl_sys::push_root(&mut thread, &mut function);
    let mut code = alloc_code(compiled.code.len()).expect("code allocation");
    write_code(&mut code, 0, &compiled.code).expect("code write");
    publish_code(&mut code).expect("code publication");
    register_real_frame_code(&thread, &code, &compiled);

    COLLECT_IN_SAFEPOINT.store(true, Ordering::SeqCst);
    thread.request_poll();
    drop(object_context);
    let old = *function;
    let (returned, count) = invoke_entry_with_function(
        &code,
        compiled.entry_offset as usize,
        std::ptr::from_mut(&mut thread),
        old.bits(),
        1,
        [old.bits(), 0, 0, 0],
        0,
    );
    assert!(!COLLECT_IN_SAFEPOINT.swap(false, Ordering::SeqCst));
    assert_eq!(count, 1);
    ReusedSlots {
        old,
        forwarded: *function,
        returned: Word::from_bits(returned),
        live_slot: thread.last_written_frame_word(live),
        stale_slot: thread.last_written_frame_word(stale),
    }
}
