//! GC-safe dynamic-extent frame chain for `catch`/`throw`, `unwind-protect`,
//! and `progv`.
//!
//! # Design
//!
//! Every native call boundary (an ordinary function/closure/builtin call
//! compiled by `ncl-codegen`) checks [`ncl_sys::Thread::pending`] after the
//! call returns. When it is set, the callee is propagating a non-local exit
//! rather than returning normally. The caller handles it in an open region
//! or returns immediately to keep propagating it. This is a return-code
//! propagation design (no raw stack/register
//! surgery): every native frame that is unwound past returns through its
//! ordinary epilogue, so frame bookkeeping the GC relies on elsewhere is
//! never disturbed. See the top-level README for the full design writeup.
//!
//! The payload of a propagating exit (the `catch` tag plus the thrown
//! value(s)) travels through the existing multiple-value return area
//! (`ncl_sys::Thread::mv`/`mv_count`), with the tag in word 0 and the
//! value(s) following. `unwind-protect` and `progv` frames intercept every
//! pass-through unconditionally (to run cleanup forms or restore bindings);
//! `catch` frames intercept only when their tag (compared with `eq`,
//! i.e. [`Word`] equality) matches word 0 of the propagating payload.
//!
//! Dynamic-frame payloads use the heap root registry because they can remain
//! active while compilation grows the per-thread root stack.

use ncl_sys::ControlFrameKind;

use crate::roots::HeapRootedWord;
use crate::{ObjectError, ThreadContext, Word, car, cdr, set_symbol_value, symbol_value};

/// One `progv` binding: the special variable symbol and the value it held
/// before this frame rebound it.
#[derive(Debug)]
pub struct ProgvBinding {
    symbol: HeapRootedWord,
    previous: HeapRootedWord,
}

/// One entry in the dynamic-extent frame chain.
#[derive(Debug)]
pub enum DynamicFrame {
    /// A `catch` frame, matched by tag identity.
    Catch { tag: HeapRootedWord },
    /// An `unwind-protect` frame; always runs its cleanup when unwound past.
    UnwindProtect { region: u64 },
    /// The exit that an `unwind-protect` suspended while its cleanup runs.
    /// Its position in the chain ties it to that activation, because region
    /// numbers repeat across functions and recursive calls.
    Cleanup {
        region: u64,
        values: Vec<HeapRootedWord>,
    },
    /// A `progv` frame; always restores its bindings when unwound past.
    Progv { bindings: Vec<ProgvBinding> },
}

fn restore_progv_bindings(
    ctx: &mut ThreadContext,
    bindings: Vec<ProgvBinding>,
) -> Result<(), ObjectError> {
    let mut result = Ok(());
    for binding in bindings.into_iter().rev() {
        let symbol = binding.symbol.get();
        let previous = binding.previous.get();
        if result.is_ok()
            && let Err(error) = set_symbol_value(ctx, symbol, previous)
        {
            result = Err(error);
        }
        if let Err(error) = binding.previous.release() {
            result = Err(error);
        }
        if let Err(error) = binding.symbol.release() {
            result = Err(error);
        }
    }
    result
}

fn release_values(values: Vec<HeapRootedWord>) -> Result<(), ObjectError> {
    let mut result = Ok(());
    for value in values.into_iter().rev() {
        if let Err(error) = value.release() {
            result = Err(error);
        }
    }
    result
}

impl DynamicFrame {
    /// The control frame this entry counts as; a suspended exit is not one.
    const fn kind(&self) -> Option<ControlFrameKind> {
        match self {
            Self::Catch { .. } => Some(ControlFrameKind::Catch),
            Self::UnwindProtect { .. } => Some(ControlFrameKind::UnwindProtect),
            Self::Cleanup { .. } => None,
            Self::Progv { .. } => Some(ControlFrameKind::Progv),
        }
    }
}

impl ThreadContext {
    fn push_frame(&mut self, frame: DynamicFrame) {
        if let Some(kind) = frame.kind() {
            self.thread.push_control_depth(kind);
        }
        self.frames.push(frame);
    }

    fn pop_frame(&mut self) -> Option<DynamicFrame> {
        let frame = self.frames.pop()?;
        if let Some(kind) = frame.kind() {
            self.thread.pop_control_depth(kind);
        }
        Some(frame)
    }

    /// Drop the suspended exits that a new exit abandons: a cleanup that is
    /// itself left non-locally never resumes the exit it interrupted. Each
    /// iteration pops one frame.
    fn discard_abandoned_cleanups(&mut self) -> Result<(), ObjectError> {
        let mut result = Ok(());
        while self.thread.pending()
            && matches!(self.frames.last(), Some(DynamicFrame::Cleanup { .. }))
        {
            if let Some(DynamicFrame::Cleanup { values, .. }) = self.pop_frame()
                && let Err(error) = release_values(values)
            {
                result = Err(error);
            }
        }
        result
    }

    /// The length of the dynamic frame chain, to be passed to
    /// [`Self::finish_non_local_exit`] after a call into Lisp returns.
    #[must_use]
    pub const fn dynamic_frame_depth(&self) -> usize {
        self.frames.len()
    }

    /// Read and clear the pending exit where Rust ends it, dropping the exits
    /// that cleanups suspended above `depth`: the call that entered them has
    /// returned, so none of them resumes. Each iteration pops one frame, and
    /// dropping it releases the roots of its saved values.
    pub fn finish_non_local_exit(&mut self, depth: usize) -> bool {
        let pending = self.take_non_local_exit();
        while self.frames.len() > depth
            && matches!(self.frames.last(), Some(DynamicFrame::Cleanup { .. }))
        {
            drop(self.pop_frame());
        }
        pending
    }

    fn restore_pending_unwind(&mut self, values: &[HeapRootedWord]) {
        if !self.thread.pending() {
            let restored = values.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
            self.thread.set_multiple_value_area(&restored);
            self.thread.set_pending(true);
        }
    }

    /// Establish a `catch` frame for `tag`.
    ///
    /// # Errors
    /// Returns an object error if this context is not registered with a runtime.
    pub fn enter_catch(&mut self, tag: Word) -> Result<(), ObjectError> {
        let tag = HeapRootedWord::new(self, tag)?;
        self.push_frame(DynamicFrame::Catch { tag });
        Ok(())
    }

    /// Leave the innermost `catch` frame.
    ///
    /// A mismatched inner catch is released while a throw is still
    /// propagating. Only the catch whose tag matches the pending payload may
    /// consume that pending exit.
    ///
    /// # Errors
    /// Returns [`ObjectError::RootStackCorrupted`] if the catch tag root cannot
    /// be released from the heap registry.
    pub fn leave_catch(&mut self) -> Result<(), ObjectError> {
        let discarded = self.discard_abandoned_cleanups();
        let pending_tag = self
            .thread
            .pending()
            .then(|| self.thread.multiple_values().first().copied())
            .flatten();
        let (handled, released) = match self.pop_frame() {
            Some(DynamicFrame::Catch { tag }) => (
                pending_tag.is_none() || pending_tag == Some(tag.get()),
                tag.release(),
            ),
            Some(
                DynamicFrame::UnwindProtect { .. }
                | DynamicFrame::Cleanup { .. }
                | DynamicFrame::Progv { .. },
            )
            | None => (pending_tag.is_none(), Ok(())),
        };
        if handled {
            self.thread.set_pending(false);
        }
        released.and(discarded)
    }

    /// Establish an `unwind-protect` frame.
    pub fn enter_unwind_protect(&mut self, region: u64) {
        self.push_frame(DynamicFrame::UnwindProtect { region });
    }

    /// Leave the innermost `unwind-protect` frame.
    ///
    /// The first leave pops the dynamic frame and, when an exit is pending,
    /// suspends its payload in the chain and clears `pending` so cleanup can
    /// run. The second leave restores that payload after cleanup and releases
    /// its roots.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectError::RootStackCorrupted`] if a saved payload root
    /// cannot be released from the heap registry.
    pub fn leave_unwind_protect(&mut self, region: u64) -> Result<(), ObjectError> {
        let discarded = self.discard_abandoned_cleanups();
        match self.frames.last() {
            Some(DynamicFrame::UnwindProtect { region: top }) if *top == region => {
                self.pop_frame();
                if self.thread.pending() {
                    let count = self.thread.mv_count();
                    let mut values = Vec::with_capacity(count);
                    for index in 0..count {
                        let Some(value) = self.thread.multiple_values().get(index).copied() else {
                            return Err(ObjectError::Layout);
                        };
                        values.push(HeapRootedWord::new(self, value)?);
                    }
                    self.push_frame(DynamicFrame::Cleanup { region, values });
                    self.thread.set_pending(false);
                }
                discarded
            }
            Some(DynamicFrame::Cleanup { region: top, .. }) if *top == region => {
                if let Some(DynamicFrame::Cleanup { values, .. }) = self.pop_frame() {
                    self.restore_pending_unwind(&values);
                    release_values(values)?;
                }
                discarded
            }
            Some(
                DynamicFrame::Catch { .. }
                | DynamicFrame::UnwindProtect { .. }
                | DynamicFrame::Cleanup { .. }
                | DynamicFrame::Progv { .. },
            )
            | None => discarded,
        }
    }

    /// Establish a `progv` frame, dynamically rebinding each symbol in the
    /// list `symbols` to the corresponding value in `values`. A symbol past
    /// the end of `values` is bound but has no value.
    ///
    /// # Errors
    /// Returns an object error when `symbols`/`values` are not proper lists
    /// of symbols, or when a symbol's value cell cannot be read or written.
    pub fn enter_progv(&mut self, symbols: Word, values: Word) -> Result<(), ObjectError> {
        let mut bindings = Vec::new();
        let mut symbol_cursor = symbols;
        let mut value_cursor = values;
        let result = (|| {
            while symbol_cursor != Word::NIL {
                let symbol = car(self, symbol_cursor)?;
                let value = if value_cursor == Word::NIL {
                    // check-added-lines: allow(unbound) CLHS PROGV binds without a value
                    Word::UNBOUND
                } else {
                    car(self, value_cursor)?
                };
                let previous = symbol_value(self, symbol)?;
                bindings.push(ProgvBinding {
                    symbol: HeapRootedWord::new(self, symbol)?,
                    previous: HeapRootedWord::new(self, previous)?,
                });
                set_symbol_value(self, symbol, value)?;
                symbol_cursor = cdr(self, symbol_cursor)?;
                if value_cursor != Word::NIL {
                    value_cursor = cdr(self, value_cursor)?;
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            return match restore_progv_bindings(self, bindings) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(rollback_error),
            };
        }
        self.push_frame(DynamicFrame::Progv { bindings });
        Ok(())
    }

    /// Establish one dynamic binding using the same frame as `progv`.
    ///
    /// # Errors
    /// Returns an object error if the symbol or its value cell is invalid.
    pub fn enter_single_binding(&mut self, symbol: Word, value: Word) -> Result<(), ObjectError> {
        let previous = symbol_value(self, symbol)?;
        let bindings = vec![ProgvBinding {
            symbol: HeapRootedWord::new(self, symbol)?,
            previous: HeapRootedWord::new(self, previous)?,
        }];
        if let Err(error) = set_symbol_value(self, symbol, value) {
            return match restore_progv_bindings(self, bindings) {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(rollback_error),
            };
        }
        self.push_frame(DynamicFrame::Progv { bindings });
        Ok(())
    }

    /// Leave the innermost `progv` frame, restoring every rebound symbol's
    /// previous value.
    ///
    /// # Errors
    /// Returns an object error if a bound symbol's value cell can no longer
    /// be written.
    pub fn leave_progv(&mut self) -> Result<(), ObjectError> {
        let discarded = self.discard_abandoned_cleanups();
        let restored = match self.pop_frame() {
            Some(DynamicFrame::Progv { bindings }) => restore_progv_bindings(self, bindings),
            Some(
                DynamicFrame::Catch { .. }
                | DynamicFrame::UnwindProtect { .. }
                | DynamicFrame::Cleanup { .. },
            )
            | None => Ok(()),
        };
        restored.and(discarded)
    }

    /// Search the catch chain for `tag` and, if it is currently established,
    /// record the propagating non-local exit that generated code and
    /// [`Self::leave_unwind_protect`]/[`Self::leave_progv`] observe via
    /// `pending`.
    ///
    /// # Errors
    /// Returns [`ObjectError::ControlError`] when no enclosing `catch`
    /// currently established `tag` (this is also how `return-from`/`go`
    /// report an escaping block or tag with no live activation, since both
    /// desugar to `throw` with a compiler-generated tag).
    pub fn throw(&mut self, tag: Word, value: Word) -> Result<(), ObjectError> {
        // Keep the tag/value available to generated dispatch even when this
        // throw escapes all active catches and returns a control error.
        self.thread.set_multiple_value_area(&[tag, value]);
        let established = self.frames.iter().any(
            |frame| matches!(frame, DynamicFrame::Catch { tag: active } if active.get() == tag),
        );
        if !established {
            return Err(ObjectError::ControlError);
        }
        self.thread.set_pending(true);
        Ok(())
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "The unit tests fail immediately on invalid runtime setup or control transitions."
)]
mod tests {
    use crate::{ObjectError, Runtime, ThreadContext, Word, make_string, make_symbol};

    fn context() -> (Runtime, ThreadContext) {
        let runtime = Runtime::new().expect("runtime"); // check-added-lines: allow(panic)
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).expect("register"); // check-added-lines: allow(panic)
        (runtime, ctx)
    }

    #[test]
    fn throw_to_an_established_tag_sets_pending_and_the_payload() {
        let (_runtime, mut ctx) = context();
        let tag = Word::fixnum(7);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        ctx.throw(tag, Word::fixnum(42)).expect("throw"); // check-added-lines: allow(panic)
        assert!(ctx.thread.pending()); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.mv_count(), 2); // check-added-lines: allow(panic)
        assert_eq!(ctx.thread.multiple_values()[0], tag); // check-added-lines: allow(panic,index)
        assert_eq!(ctx.thread.multiple_values()[1], Word::fixnum(42)); // check-added-lines: allow(panic,index)
        let _ = ctx.leave_catch();
        assert!(!ctx.thread.pending()); // check-added-lines: allow(panic)
    }

    #[test]
    fn throw_to_a_missing_tag_is_a_control_error() {
        let (_runtime, mut ctx) = context();
        let tag = Word::fixnum(9);
        let value = Word::fixnum(1);
        let result = ctx.throw(tag, value);
        assert_eq!(result, Err(ObjectError::ControlError));
        assert!(!ctx.thread.pending());
        assert_eq!(ctx.thread.multiple_values()[0], tag);
        assert_eq!(ctx.thread.multiple_values()[1], value);
    }

    #[test]
    fn throw_finds_an_outer_tag_while_an_inner_catch_is_also_active() {
        let (_runtime, mut ctx) = context();
        let outer = Word::fixnum(1);
        let inner = Word::fixnum(2);
        ctx.enter_catch(outer).expect("enter outer catch"); // check-added-lines: allow(panic)
        ctx.enter_catch(inner).expect("enter inner catch"); // check-added-lines: allow(panic)
        // Selecting the innermost *matching* frame is generated code's job
        // (it dispatches to whichever of its own open regions' tags match,
        // innermost first); this only exercises that the frame search does
        // not stop at a non-matching innermost frame.
        ctx.throw(outer, Word::fixnum(99)).expect("throw"); // check-added-lines: allow(panic)
        assert!(ctx.thread.pending());
        assert_eq!(ctx.thread.multiple_values()[0], outer);
        let _ = ctx.leave_catch();
        assert!(ctx.thread.pending());
        let _ = ctx.leave_catch();
        assert!(!ctx.thread.pending());
    }

    #[test]
    fn unwind_protect_pass_through_leaves_pending_set_for_the_enclosing_catch() {
        let (_runtime, mut ctx) = context();
        let tag = Word::fixnum(3);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        ctx.enter_unwind_protect(1);
        ctx.throw(tag, Word::fixnum(5)).expect("throw");
        // Leaving unwind-protect on the pass-through path pops its frame but
        // does not touch `pending`, since the cleanup forms run next and the
        // exit is still propagating outward to the enclosing catch.
        ctx.leave_unwind_protect(1).expect("save pending exit");
        ctx.leave_unwind_protect(1).expect("restore pending exit");
        assert!(ctx.thread.pending());
        assert_eq!(ctx.thread.multiple_values()[0], tag);
        assert_eq!(ctx.thread.multiple_values()[1], Word::fixnum(5));
        let _ = ctx.leave_catch();
        assert!(!ctx.thread.pending());
    }

    #[test]
    fn progv_binds_and_restores_the_previous_value() {
        let (runtime, mut ctx) = context();
        let name = make_string(&mut ctx, &runtime, &['X']).expect("name");
        let symbol = make_symbol(&mut ctx, &runtime, name).expect("symbol");
        crate::set_symbol_value(&mut ctx, symbol, Word::fixnum(1)).expect("seed");
        let list = crate::make_cons(&mut ctx, &runtime, symbol, Word::NIL).expect("list");
        let values = crate::make_cons(&mut ctx, &runtime, Word::fixnum(2), Word::NIL).expect("vs");
        ctx.enter_progv(list, values).expect("enter");
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(2)));
        ctx.leave_progv().expect("leave");
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(1)));
    }

    #[test]
    fn progv_leaves_symbols_without_a_supplied_value_unbound() {
        let (runtime, mut ctx) = context();
        let name = make_string(&mut ctx, &runtime, &['X']).expect("name");
        let symbol = make_symbol(&mut ctx, &runtime, name).expect("symbol");
        crate::set_symbol_value(&mut ctx, symbol, Word::fixnum(1)).expect("seed");
        let list = crate::make_cons(&mut ctx, &runtime, symbol, Word::NIL).expect("list");
        ctx.enter_progv(list, Word::NIL).expect("enter");
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::UNBOUND));
        ctx.leave_progv().expect("leave");
        assert_eq!(crate::symbol_value(&ctx, symbol), Ok(Word::fixnum(1)));
    }

    #[test]
    fn single_binding_restores_nested_values_after_gc_and_throw() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = context();
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let mut symbol = make_symbol(&mut ctx, &runtime, name)?;
        let root = crate::push_root(&mut ctx, &mut symbol);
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
        assert!(crate::pop_root(&mut ctx, root));
        Ok(())
    }

    #[test]
    fn single_binding_failure_does_not_push_a_frame() -> Result<(), ObjectError> {
        let (runtime, mut ctx) = context();
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let symbol = make_symbol(&mut ctx, &runtime, name)?;
        ctx.enter_single_binding(symbol, Word::fixnum(8))?;
        ctx.enter_catch(Word::fixnum(3))?;
        assert!(
            ctx.enter_single_binding(Word::fixnum(1), Word::NIL)
                .is_err()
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
        let (runtime, mut ctx) = context();
        let name = make_string(&mut ctx, &runtime, &['X'])?;
        let mut symbol = make_symbol(&mut ctx, &runtime, name)?;
        let root = crate::push_root(&mut ctx, &mut symbol);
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
        assert!(crate::pop_root(&mut ctx, root));
        Ok(())
    }

    #[test]
    fn thrown_heap_value_survives_gc_across_several_frames_under_stress_and_forwarding() {
        let (runtime, mut ctx) = context();
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);
        let tag = Word::fixnum(11);
        ctx.enter_catch(tag).expect("enter catch"); // check-added-lines: allow(panic)
        // Simulate several intervening `unwind-protect` frames (as if the
        // throw were several native call frames deep) that must not disturb
        // the payload while GC runs during their own bookkeeping.
        ctx.enter_unwind_protect(1);
        ctx.enter_unwind_protect(2);
        ctx.enter_unwind_protect(3);

        // A freshly-consed value: nothing but the throw's own bookkeeping
        // roots it once thrown.
        let thrown = crate::make_cons(&mut ctx, &runtime, Word::fixnum(7), Word::NIL)
            .expect("cons the thrown value");
        ctx.throw(tag, thrown).expect("throw");

        // GC runs (as it would at a safepoint inside any of the intervening
        // frames' own calls) while the exit is in flight.
        ctx.collect(true).expect("collect");

        // The frame chain's own roots (the `catch` tag) must also have
        // survived and still compare correctly post-collection.
        assert!(ctx.thread.pending());
        assert_eq!(ctx.thread.multiple_values()[0], tag);
        let forwarded = ctx.thread.multiple_values()[1];
        assert_eq!(crate::car(&ctx, forwarded), Ok(Word::fixnum(7)));

        ctx.leave_unwind_protect(3).expect("save pending exit");
        ctx.leave_unwind_protect(3).expect("restore pending exit");
        ctx.leave_unwind_protect(2).expect("leave middle frame");
        ctx.leave_unwind_protect(1).expect("leave outer frame");
        let _ = ctx.leave_catch();
        assert!(!ctx.thread.pending());
    }
}
