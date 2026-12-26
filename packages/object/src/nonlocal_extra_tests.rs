#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "The unit tests expect valid runtime setup and control transitions."
)]
mod tests {
    use crate::{
        ObjectError, Runtime, ThreadContext, Word, make_string, make_symbol, pop_root, push_root,
        string_length,
    };

    fn context() -> Result<(Runtime, ThreadContext), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        Ok((runtime, ctx))
    }

    #[test]
    fn single_binding_restores_nested_values_after_gc_and_throw() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = context()?;
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let mut symbol = make_symbol(&mut ctx, &runtime, name)?;
        let root = push_root(&mut ctx, &mut symbol);
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::UNBOUND));
        ctx.enter_single_binding(symbol, Word::fixnum(1))?;
        ctx.enter_catch(Word::fixnum(3))?;
        ctx.enter_single_binding(symbol, Word::fixnum(2))?;
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        ctx.collect(true)?;
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(2)));
        ctx.throw(Word::fixnum(3), Word::fixnum(4))?;
        ctx.leave_progv()?;
        assert!(ctx.thread.pending());
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(1)));
        ctx.leave_catch()?;
        ctx.leave_progv()?;
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::UNBOUND));
        assert!(pop_root(&mut ctx, root));
        Ok(())
    }

    #[test]
    fn single_binding_failure_does_not_push_a_frame() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = context()?;
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let symbol = make_symbol(&mut ctx, &runtime, name)?;
        ctx.enter_single_binding(symbol, Word::fixnum(8))?;
        ctx.enter_catch(Word::fixnum(3))?;
        assert!(
            ctx.enter_single_binding(Word::fixnum(1), Word::NIL)
                .is_err()
        );
        assert_eq!(
            ctx.enter_single_binding(Word::TRUE, Word::NIL),
            Err(ObjectError::TypeError)
        );
        ctx.throw(Word::fixnum(3), Word::NIL)?;
        ctx.leave_catch()?;
        assert!(!ctx.thread.pending());
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(8)));
        ctx.leave_progv()?;
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::UNBOUND));
        Ok(())
    }

    #[test]
    fn single_binding_roots_previous_heap_value() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = context()?;
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let mut symbol = make_symbol(&mut ctx, &runtime, name)?;
        let root = push_root(&mut ctx, &mut symbol);
        let previous = make_string(&mut ctx, &runtime, &['o', 'l', 'd'])?;
        crate::set_symbol_value(&mut ctx, symbol, previous)?;
        ctx.enter_single_binding(symbol, Word::fixnum(9))?;
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        ctx.collect(true)?;
        ctx.leave_progv()?;
        let restored = crate::symbol_value(&ctx, symbol)?;
        assert_eq!(crate::string_ref(&ctx, restored, 0), Ok('o'));
        assert_eq!(crate::string_ref(&ctx, restored, 2), Ok('d'));
        assert!(pop_root(&mut ctx, root));
        Ok(())
    }

    #[test]
    fn unwind_protect_restores_all_pending_values() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        let tag = Word::fixnum(4);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(2);
        ctx.thread
            .set_multiple_value_area(&[tag, Word::fixnum(6), Word::fixnum(7)]);
        ctx.thread.set_pending(true);
        ctx.leave_unwind_protect(2).expect("save values"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(2).expect("restore values"); // check-added-lines: allow(panic)
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.mv_count(), 3); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.multiple_values()[1], Word::fixnum(6)); // check-added-lines: allow(panic,index)
        assert_eq!(ctx.thread.multiple_values()[2], Word::fixnum(7)); // check-added-lines: allow(panic,index)
        let _ = ctx.leave_catch();
    }

    #[test]
    fn nested_cleanup_preserves_the_newest_pending_payload() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        let outer_tag = Word::fixnum(10);
        let cleanup_tag = Word::fixnum(11);
        ctx.enter_catch(outer_tag).expect("enter outer catch"); // check-added-lines: allow(panic)
        ctx.enter_catch(cleanup_tag).expect("enter cleanup catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(1);
        ctx.throw(outer_tag, Word::fixnum(1)).expect("outer throw");
        ctx.leave_unwind_protect(1).expect("save outer payload");
        ctx.throw(cleanup_tag, Word::fixnum(2))
            .expect("cleanup throw");
        ctx.leave_unwind_protect(1).expect("cleanup takes priority");
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.multiple_values()[0], cleanup_tag); // check-added-lines: allow(panic,index)
        assert_eq!(ctx.thread.multiple_values()[1], Word::fixnum(2)); // check-added-lines: allow(panic,index)
        ctx.leave_catch().expect("consume cleanup throw");
        assert!(!ctx.thread.pending()); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("leave outer catch");
    }

    #[test]
    fn nested_cleanup_restores_the_outer_payload_after_inner_catch() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let outer_tag = Word::fixnum(20);
        let inner_tag = Word::fixnum(21);
        ctx.enter_catch(outer_tag).expect("enter outer catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(2);
        ctx.throw(outer_tag, Word::fixnum(3)).expect("outer throw");
        ctx.leave_unwind_protect(2).expect("save outer payload");
        ctx.enter_catch(inner_tag).expect("enter inner catch"); // check-added-lines: allow(panic)
        ctx.throw(inner_tag, Word::fixnum(4)).expect("inner throw");
        ctx.leave_catch().expect("consume inner throw");
        ctx.leave_unwind_protect(2).expect("restore outer payload");
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.multiple_values()[0], outer_tag); // check-added-lines: allow(panic,index)
        assert_eq!(ctx.thread.multiple_values()[1], Word::fixnum(3)); // check-added-lines: allow(panic,index)
        ctx.leave_catch().expect("consume outer throw");
    }

    #[test]
    fn catch_tag_survives_thread_root_growth() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let tag = make_string(&mut ctx, &runtime, &['t'; 16]).expect("tag"); // check-added-lines: allow(panic)
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)

        let mut stack_value = Word::fixnum(1);
        let token = push_root(&mut ctx, &mut stack_value);
        ctx.collect(true).expect("collect"); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("leave catch"); // check-added-lines: allow(panic)
        assert!(pop_root(&mut ctx, token)); // check-added-lines: allow(panic)
    }

    #[test]
    fn pending_exit_values_survive_thread_root_growth_during_cleanup() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let value = make_string(&mut ctx, &runtime, &['v'; 32]).expect("value"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(9);
        ctx.thread
            .set_multiple_value_area(&[Word::fixnum(7), value]);
        ctx.thread.set_pending(true);
        ctx.leave_unwind_protect(9).expect("save values"); // check-added-lines: allow(panic)

        let mut stack_value = Word::fixnum(1);
        let token = push_root(&mut ctx, &mut stack_value);
        ctx.collect(true).expect("collect"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(9).expect("restore values"); // check-added-lines: allow(panic)

        let moved_value = *ctx.thread.multiple_values().get(1).expect("pending value"); // check-added-lines: allow(panic)
        assert_eq!(string_length(&ctx, moved_value), Ok(32));
        assert!(pop_root(&mut ctx, token)); // check-added-lines: allow(panic)
    }

    #[test]
    fn a_callee_reusing_a_region_number_keeps_the_callers_cleanup() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let tag = Word::fixnum(12);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(0);
        ctx.enter_unwind_protect(0);
        ctx.throw(tag, Word::fixnum(1)).expect("throw"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("save inner"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("restore inner"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("save outer"); // check-added-lines: allow(panic)
        assert!(!ctx.thread.pending()); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("restore outer"); // check-added-lines: allow(panic)
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("consume throw"); // check-added-lines: allow(panic)
        assert!(!ctx.thread.pending()); // check-added-lines: allow(panic)
    }

    #[test]
    fn an_exit_from_a_cleanup_abandons_the_suspended_exit() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let outer_tag = Word::fixnum(13);
        let inner_tag = Word::fixnum(14);
        ctx.enter_catch(inner_tag).expect("enter inner catch"); // check-added-lines: allow(panic)
        ctx.enter_progv(Word::NIL, Word::NIL).expect("enter progv"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(0);
        ctx.throw(inner_tag, Word::fixnum(1)).expect("throw"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("save"); // check-added-lines: allow(panic)
        ctx.enter_catch(outer_tag).expect("enter cleanup catch"); // check-added-lines: allow(panic)
        ctx.throw(inner_tag, Word::fixnum(2))
            .expect("cleanup throw"); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("pass the cleanup catch"); // check-added-lines: allow(panic)
        ctx.leave_progv().expect("leave progv"); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("consume cleanup throw"); // check-added-lines: allow(panic)
        assert!(!ctx.thread.pending()); // check-added-lines: allow(panic)
        assert!(ctx.frames.is_empty()); // check-added-lines: allow(panic)
    }

    #[test]
    fn finishing_an_exit_drops_only_the_suspensions_above_the_call() {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        let tag = Word::fixnum(15);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(0);
        ctx.throw(tag, Word::fixnum(1)).expect("throw"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("save"); // check-added-lines: allow(panic)
        let depth = ctx.dynamic_frame_depth();
        ctx.enter_unwind_protect(0);
        ctx.throw(tag, Word::fixnum(2)).expect("inner throw"); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("inner save"); // check-added-lines: allow(panic)
        ctx.throw(tag, Word::fixnum(3)).expect("cleanup throw"); // check-added-lines: allow(panic)
        assert!(ctx.finish_non_local_exit(depth)); // check-added-lines: allow(panic)
        assert_eq!(ctx.dynamic_frame_depth(), depth); // check-added-lines: allow(panic)
        ctx.leave_unwind_protect(0).expect("resume outer exit"); // check-added-lines: allow(panic)
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        ctx.leave_catch().expect("consume the outer exit"); // check-added-lines: allow(panic)
        assert!(ctx.frames.is_empty()); // check-added-lines: allow(panic)
    }
}
