//! An uninterned symbol keeps one expansion identity when macroexpansion
//! collects.
//!
//! The proxy macro runs the same collect path as generated code: a captured
//! native frame, `enter_native`, a minor collection, and `leave_native`. The
//! form `(progn G (M) G)` is rooted across the call, so the late `G` reads the
//! symbol's address after collection. A table that keys identities on stale
//! addresses hands the late reference a second identity.
//!
//! The collect runs with the conservative stack scan disabled. The expander's
//! live frames retain the first `G` address, and the scan would pin the symbol
//! instead of relocating it, hiding the stale key this regression must observe.
//! Every needed word is precisely rooted, so the scan is not what keeps them
//! alive.

use ncl_arrays::{ArrayOptions, make_array};
use ncl_compiler_front::{
    Expr, FormExpander, FrontError, MacroCaller, MacroRegistry, SymbolRef, form::UninternedTable,
};
use ncl_object::{
    ArrayElementType, Package, Runtime, ThreadContext, Word, car, make_cons,
    make_specialized_array, make_string, make_symbol, pop_heap_root, push_heap_root,
    set_symbol_macro,
};
use ncl_sys::{CodeObjectMetadata, SafepointMap, alloc_code, publish_code};

fn frame_safepoint_map() -> SafepointMap {
    let mut bytes = vec![0; 16];
    bytes[4..6].copy_from_slice(&5_u16.to_le_bytes());
    bytes[6..8].copy_from_slice(&5_u16.to_le_bytes());
    bytes[8..10].copy_from_slice(&5_u16.to_le_bytes());
    bytes.push(0b0001_0100);
    SafepointMap::decode(&bytes, 1).unwrap_or_else(|error| panic!("safepoint map: {error:?}"))
}

/// Collect through a captured native frame, exactly as a generated safepoint
/// poll does.
fn collect_at_safepoint(ctx: &mut ThreadContext) {
    let mut code = alloc_code(16).unwrap_or_else(|error| panic!("code allocation: {error:?}"));
    publish_code(&mut code).unwrap_or_else(|error| panic!("code publication: {error:?}"));
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: code.len(),
        frame_words: 5,
        function_name: "uninterned-identity".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: frame_safepoint_map(),
        debug_table: Vec::new(),
    };
    ctx.thread_access()
        .register_code(&code, metadata)
        .unwrap_or_else(|error| panic!("code metadata: {error:?}"));
    let mut storage = [Word::NIL; 8];
    // A five-word frame reads indices 3..=6 at and above the base and index 4
    // one word below it, all inside this eight-word allocation.
    let frame = storage[3..].as_mut_ptr();
    ctx.thread_access().request_poll();
    ctx.thread_access()
        .capture_native_frame(frame.addr(), code.address());
    ctx.thread_access().enter_native();
    ctx.collect(false)
        .unwrap_or_else(|error| panic!("collection: {error:?}"));
    ctx.thread_access().leave_native();
}

struct CollectingCaller;

impl MacroCaller for CollectingCaller {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        collect_at_safepoint(ctx);
        Ok(Word::NIL)
    }
}

fn intern(ctx: &mut ThreadContext, runtime: &Runtime, package: &str, name: &str) -> Word {
    let package = runtime
        .ensure_package(ctx, package)
        .unwrap_or_else(|error| panic!("package {package}: {error:?}"));
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap_or_else(|error| panic!("intern {name}: {error:?}"))
        .0
}

/// Build `(progn G (M) G)` and return it with the cons that holds the late `G`.
fn build_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    progn: Word,
    macro_name: Word,
    symbol: Word,
) -> (Word, Word) {
    let last = make_cons(ctx, runtime, symbol, Word::NIL)
        .unwrap_or_else(|error| panic!("late symbol cons: {error:?}"));
    let call = make_cons(ctx, runtime, macro_name, Word::NIL)
        .unwrap_or_else(|error| panic!("macro call cons: {error:?}"));
    let call_then_last = make_cons(ctx, runtime, call, last)
        .unwrap_or_else(|error| panic!("macro call and late symbol cons: {error:?}"));
    let first_symbol = make_cons(ctx, runtime, symbol, call_then_last)
        .unwrap_or_else(|error| panic!("first symbol cons: {error:?}"));
    let form = make_cons(ctx, runtime, progn, first_symbol)
        .unwrap_or_else(|error| panic!("progn cons: {error:?}"));
    (form, last)
}

fn variable_ref(expr: &Expr) -> &SymbolRef {
    match expr {
        Expr::Variable(reference) => reference,
        other => panic!("expected a variable reference, got {other:?}"),
    }
}

#[test]
fn a_collection_during_macroexpansion_keeps_one_uninterned_identity() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ctx.thread_access().set_conservative_scan_for_test(false);

    let progn = intern(&mut ctx, &runtime, "COMMON-LISP", "PROGN");
    let macro_name = intern(&mut ctx, &runtime, "COMMON-LISP-USER", "COLLECTING-MACRO");
    set_symbol_macro(&mut ctx, macro_name, true)
        .unwrap_or_else(|error| panic!("mark macro: {error:?}"));

    let name = make_string(&mut ctx, &runtime, &['G'])
        .unwrap_or_else(|error| panic!("symbol name: {error:?}"));
    let mut symbol = Box::new(
        make_symbol(&mut ctx, &runtime, name)
            .unwrap_or_else(|error| panic!("uninterned symbol: {error:?}")),
    );
    let symbol_root = push_heap_root(&runtime, &mut symbol);

    let (form_word, last_word) = build_form(&mut ctx, &runtime, progn, macro_name, *symbol);
    let mut form = Box::new(form_word);
    let mut last = Box::new(last_word);
    let form_root = push_heap_root(&runtime, &mut form);
    let last_root = push_heap_root(&runtime, &mut last);
    let old_symbol = Box::new(Word::from_bits(symbol.bits()));

    let registry = MacroRegistry::new();
    let mut caller = CollectingCaller;
    let expanded = {
        let mut expander = FormExpander::new(&mut ctx, &runtime, &registry);
        expander.set_caller(&mut caller);
        expander.expand(*form)
    }
    .unwrap_or_else(|error| panic!("expand: {error:?}"));

    let Expr::Progn(forms) = expanded else {
        panic!("expected a progn, got {expanded:?}");
    };
    assert_eq!(forms.len(), 3, "the proxy form must keep three body forms");
    let first = variable_ref(&forms[0]);
    let third = variable_ref(&forms[2]);
    assert!(
        first.is_uninterned(),
        "the proxy symbol must stay uninterned"
    );
    assert_eq!(
        first, third,
        "one uninterned symbol must keep one expansion identity across a collection"
    );
    assert_ne!(
        *symbol, *old_symbol,
        "the uninterned symbol must move for this regression to observe identity"
    );
    let late_reference =
        car(&ctx, *last).unwrap_or_else(|error| panic!("late symbol car: {error:?}"));
    assert_eq!(
        late_reference, *symbol,
        "collection must update the form's late symbol reference"
    );

    assert!(pop_heap_root(&runtime, last_root));
    assert!(pop_heap_root(&runtime, form_root));
    assert!(pop_heap_root(&runtime, symbol_root));
}

#[test]
fn arrays_keep_one_identity_across_a_collection() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ctx.thread_access().set_conservative_scan_for_test(false);

    let mut table = UninternedTable::new(&mut ctx);
    let mut array = Box::new(
        make_array(
            &mut ctx,
            &runtime,
            &[2],
            ArrayOptions {
                element_type: ArrayElementType::T,
                initial_element: Word::NIL,
                adjustable: false,
                fill_pointer: None,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )
        .unwrap_or_else(|error| panic!("array allocation: {error:?}")),
    );
    let mut specialized = Box::new(
        make_specialized_array(
            &mut ctx,
            &runtime,
            ArrayElementType::Fixnum,
            &[Word::fixnum(1)],
        )
        .unwrap_or_else(|error| panic!("specialized array allocation: {error:?}")),
    );
    let array_root = push_heap_root(&runtime, &mut array);
    let specialized_root = push_heap_root(&runtime, &mut specialized);

    let array_identity = table
        .object_identity(&mut ctx, *array)
        .unwrap_or_else(|error| panic!("array identity: {error:?}"));
    let specialized_identity = table
        .specialized_array_identity(&mut ctx, *specialized)
        .unwrap_or_else(|error| panic!("specialized array identity: {error:?}"));

    collect_at_safepoint(&mut ctx);

    assert_eq!(
        table
            .object_identity(&mut ctx, *array)
            .unwrap_or_else(|error| panic!("repeated array identity: {error:?}")),
        array_identity,
        "an array must keep one identity across a collection"
    );
    assert_eq!(
        table
            .specialized_array_identity(&mut ctx, *specialized)
            .unwrap_or_else(|error| panic!("repeated specialized array identity: {error:?}")),
        specialized_identity,
        "a specialized array must keep one identity across a collection"
    );

    drop(table);
    assert!(pop_heap_root(&runtime, specialized_root));
    assert!(pop_heap_root(&runtime, array_root));
}
