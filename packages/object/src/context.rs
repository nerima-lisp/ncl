//! Per-mutator thread registration and control state.

mod evaluator_access;
mod standard_packages;
use evaluator_access::EvaluatorAccessSlot;

use crate::{LispError, ObjectError, Runtime};
use core::cell::Cell;
use ncl_sys::{
    Heap, RootToken, RuntimeErrorPayloadKind, RuntimeErrorPayloadSlot, RuntimeErrorSource,
    StorageCondition, Thread, Word,
};
use std::sync::Arc;

#[cfg(debug_assertions)]
thread_local! {
    static REGISTRATION_FORBIDDEN: Cell<bool> = const { Cell::new(false) };
}

#[cfg(debug_assertions)]
struct RegistrationGuard(bool);

#[cfg(debug_assertions)]
impl Drop for RegistrationGuard {
    fn drop(&mut self) {
        REGISTRATION_FORBIDDEN.with(|forbidden| forbidden.set(self.0));
    }
}

impl RuntimeErrorPayloadKind for ObjectError {
    const SOURCE: RuntimeErrorSource = RuntimeErrorSource::Object;
}

impl RuntimeErrorPayloadKind for LispError {
    const SOURCE: RuntimeErrorSource = RuntimeErrorSource::Lisp;
}

struct RuntimeErrorPayloadCapability<'a, T: RuntimeErrorPayloadKind> {
    thread: &'a mut Thread,
    payload: &'a mut RuntimeErrorPayloadSlot<T>,
}

impl<T: RuntimeErrorPayloadKind> RuntimeErrorPayloadCapability<'_, T> {
    const fn record(self, payload: T) {
        self.thread
            .record_runtime_error_payload(self.payload, payload);
    }

    const fn take(self) -> Option<T> {
        self.thread.take_runtime_error_payload(self.payload)
    }
}

/// Typed runtime errors taken when generated code returns to its Rust caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PendingRuntimeErrors {
    /// Object-layer runtime error.
    pub object: Option<ObjectError>,
    /// Typed Lisp condition.
    pub lisp: Option<LispError>,
    /// Direct native runtime error.
    pub native: Option<ncl_sys::NativeError>,
}

pub type ConditionHandlerInvoker =
    fn(&mut ThreadContext, Word, &[Word]) -> Result<Word, ObjectError>;

#[derive(Debug)]
pub struct ThreadContext {
    pub(crate) thread: ncl_sys::OwnedThread,
    pub(crate) registered: bool,
    heap: Option<Arc<Heap>>,
    pub(crate) canonical_symbols: Option<crate::runtime::SharedCanonicalSymbols>,
    bindings: Vec<(u32, Word)>,
    values: Vec<Word>,
    pending: RuntimeErrorPayloadSlot<ObjectError>,
    pending_lisp_error: RuntimeErrorPayloadSlot<LispError>,
    pending_condition: Box<Cell<Word>>,
    has_pending_condition: bool,
    pending_condition_root: Option<RootToken>,
    pub(crate) handler: Option<usize>,
    pub(crate) cleanup: Option<usize>,
    pub(crate) catch: Option<usize>,
    condition_handler_head: Box<Cell<Word>>,
    condition_handler_root: Option<RootToken>,
    condition_handler_disabled_depths: Vec<(i64, i64)>,
    condition_handler_invoker: Option<ConditionHandlerInvoker>,
    pub(crate) gc_stress: bool,
    /// Active `catch`/`unwind-protect`/`progv` dynamic-extent frames,
    /// innermost last. See [`crate::nonlocal`].
    pub(crate) frames: Vec<crate::nonlocal::DynamicFrame>,
    pub(crate) stack_reserve: Option<crate::stack_reserve::StackReserve>,
    evaluator_access: EvaluatorAccessSlot,
}
impl ThreadContext {
    /// Create an unregistered context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            thread: ncl_sys::OwnedThread::new(Thread::new()),
            registered: false,
            heap: None,
            canonical_symbols: None,
            bindings: Vec::new(),
            values: Vec::new(),
            pending: RuntimeErrorPayloadSlot::new(),
            pending_lisp_error: RuntimeErrorPayloadSlot::new(),
            pending_condition: Box::new(Cell::new(Word::NIL)),
            has_pending_condition: false,
            pending_condition_root: None,
            handler: None,
            cleanup: None,
            catch: None,
            condition_handler_head: Box::new(Cell::new(Word::NIL)),
            condition_handler_root: None,
            condition_handler_disabled_depths: Vec::new(),
            condition_handler_invoker: None,
            gc_stress: false,
            frames: Vec::new(),
            stack_reserve: None,
            evaluator_access: EvaluatorAccessSlot::default(),
        }
    }

    /// Register this context with a runtime.
    ///
    /// The thread state is heap allocated, so moving this context after registration is safe.
    /// The `runtime` must outlive every registered context so its rooted tables remain valid
    /// while the context can collect from the shared heap.
    ///
    /// # Errors
    ///
    /// Returns the storage condition reported by the heap.
    ///
    /// # Panics
    ///
    /// In debug builds, panics when registration is forbidden during initialization.
    pub fn register(&mut self, runtime: &Runtime) -> Result<(), ObjectError> {
        #[cfg(debug_assertions)]
        REGISTRATION_FORBIDDEN.with(|forbidden| {
            debug_assert!(
                !forbidden.get(),
                "nested context registration during initialization"
            );
        });
        ncl_sys::register_thread(&runtime.heap, &mut self.thread).map_err(ObjectError::from)?;
        self.registered = true;
        self.heap = Some(Arc::clone(&runtime.heap));
        if self.gc_stress {
            runtime.heap.set_release_all_groups(true);
        }
        self.canonical_symbols = Some(Arc::clone(&runtime.canonical_symbols));
        self.condition_handler_root =
            Some(self.thread.push_root_cell(&self.condition_handler_head));
        self.pending_condition_root = Some(self.thread.push_root_cell(&self.pending_condition));
        self.ensure_standard_packages(runtime)
    }

    /// Run initialization while checking for another context on the same thread.
    ///
    /// In debug builds, registering another context inside `f` panics. The check
    /// is restored even if `f` unwinds.
    pub fn without_nested_registration<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        #[cfg(debug_assertions)]
        let _guard =
            RegistrationGuard(REGISTRATION_FORBIDDEN.with(|forbidden| forbidden.replace(true)));
        f(self)
    }
    pub(crate) fn push_heap_root_cell(&self, value: &Cell<Word>) -> Result<RootToken, ObjectError> {
        let Some(heap) = self.heap.as_ref() else {
            return Err(ObjectError::Layout);
        };
        Ok(ncl_sys::push_heap_root_cell(heap, value))
    }
    pub(crate) const fn heap(&self) -> Option<&Arc<Heap>> {
        self.heap.as_ref()
    }
    /// Bind a special variable, preserving stack order.
    pub fn bind(&mut self, index: u32, value: Word) {
        self.bindings.push((index, value));
    }
    /// Remove the latest binding for an index.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectError::Unbound`] when no binding exists.
    pub fn unbind(&mut self, index: u32) -> Result<Word, ObjectError> {
        if let Some(position) = self.bindings.iter().rposition(|(key, _)| *key == index) {
            Ok(self.bindings.remove(position).1)
        } else {
            Err(ObjectError::Unbound)
        }
    }
    /// Set multiple values.
    pub fn set_values(&mut self, values: &[Word]) {
        self.values.clear();
        self.values.extend_from_slice(values);
    }
    /// Publish native return values into the thread's multiple-value area.
    ///
    /// # Errors
    /// Returns [`ObjectError::Layout`] when the result exceeds the native ABI area.
    pub fn set_multiple_value_area(&mut self, values: &[Word]) -> Result<(), ObjectError> {
        if values.len() > ncl_sys::MULTIPLE_VALUE_AREA_WORDS {
            return Err(ObjectError::Layout);
        }
        self.thread.set_multiple_value_area(values);
        Ok(())
    }
    /// Read multiple values.
    #[must_use]
    pub fn values(&self) -> &[Word] {
        &self.values
    }
    /// Record a pending condition.
    pub const fn set_pending(&mut self, error: ObjectError) {
        RuntimeErrorPayloadCapability {
            thread: self.thread.get_mut(),
            payload: &mut self.pending,
        }
        .record(error);
    }
    /// Take the pending condition.
    pub const fn take_pending(&mut self) -> Option<ObjectError> {
        RuntimeErrorPayloadCapability {
            thread: self.thread.get_mut(),
            payload: &mut self.pending,
        }
        .take()
    }
    /// Whether no Rust-side boundary error is pending.
    #[must_use]
    pub const fn pending_is_none(&self) -> bool {
        self.pending.is_none()
    }
    pub const fn set_pending_lisp_error(&mut self, error: LispError) {
        RuntimeErrorPayloadCapability {
            thread: self.thread.get_mut(),
            payload: &mut self.pending_lisp_error,
        }
        .record(error);
    }
    /// Take the pending typed Lisp condition, if one was recorded.
    pub const fn take_pending_lisp_error(&mut self) -> Option<LispError> {
        RuntimeErrorPayloadCapability {
            thread: self.thread.get_mut(),
            payload: &mut self.pending_lisp_error,
        }
        .take()
    }
    /// Take the direct native error, clearing its source flag even when empty.
    pub fn take_pending_native_error(&mut self) -> Option<ncl_sys::NativeError> {
        self.thread.take_native_error()
    }
    /// Take every typed runtime error payload and clear all three source flags.
    pub fn take_pending_runtime_errors(&mut self) -> PendingRuntimeErrors {
        let object = self.take_pending();
        let lisp = self.take_pending_lisp_error();
        let native = self.take_pending_native_error();
        PendingRuntimeErrors {
            object,
            lisp,
            native,
        }
    }
    /// Store the condition object produced for the latest typed builtin error.
    pub fn set_pending_condition(&mut self, condition: Word) {
        self.pending_condition.set(condition);
        self.has_pending_condition = true;
    }
    /// Take the pending condition object, if one was produced at the builtin boundary.
    pub fn take_pending_condition(&mut self) -> Option<Word> {
        if std::mem::take(&mut self.has_pending_condition) {
            Some(self.pending_condition.replace(Word::NIL))
        } else {
            None
        }
    }
    /// Run a collection for this registered context.
    ///
    /// # Errors
    /// Returns a storage error if this context is not registered.
    pub fn collect(&mut self, full: bool) -> Result<(), ObjectError> {
        self.require_registered()?;
        ncl_sys::collect(&mut self.thread, full);
        Ok(())
    }
    /// Force a full collection before every object allocation when enabled.
    ///
    /// The heap then keeps no empty pages, so a stale pointer into one faults.
    pub fn set_gc_stress(&mut self, on: bool) {
        self.gc_stress = on;
        if let Some(heap) = &self.heap {
            heap.set_release_all_groups(on);
        }
    }
    /// Check the control stack against `floor` instead of the thread's own.
    pub fn set_stack_floor(&mut self, floor: usize) {
        self.thread.set_stack_floor(floor);
    }
    /// Configure strict stale-word checking for this context's heap.
    pub fn set_strict_forwarding(&self, on: bool) {
        ncl_sys::set_strict_forwarding(&self.thread, on);
    }
    /// Reject a forwarded word when strict forwarding is enabled.
    ///
    /// # Errors
    /// Returns [`ObjectError::ForwardingViolation`] when `object` is a forwarder.
    pub fn validate_forwarding(&self, object: Word) -> Result<(), ObjectError> {
        if ncl_sys::is_forwarding_violation(&self.thread, object) {
            Err(ObjectError::ForwardingViolation)
        } else {
            Ok(())
        }
    }
    #[must_use]
    pub fn condition_handler_head(&self) -> Word {
        self.condition_handler_head.get()
    }
    pub fn set_condition_handler_head(&mut self, head: Word) {
        self.condition_handler_head.set(head);
    }
    /// Whether a handler group at `depth` is hidden during a handler call.
    #[must_use]
    pub fn condition_handler_depth_disabled(&self, depth: i64) -> bool {
        self.condition_handler_disabled_depths
            .iter()
            .any(|&(depth_from, depth_through)| depth_from <= depth && depth <= depth_through)
    }
    /// Hide handler groups from `depth` through `depth_through` during a handler call.
    pub fn disable_condition_handler_depth(&mut self, depth: i64, depth_through: i64) {
        self.condition_handler_disabled_depths
            .push((depth, depth_through));
    }
    /// Re-enable the most recently disabled handler group.
    pub fn restore_condition_handler_depth(&mut self) {
        self.condition_handler_disabled_depths.pop();
    }
    pub const fn root_condition_handler_head(&mut self) -> bool {
        self.condition_handler_root.is_none()
    }
    pub const fn unroot_condition_handler_head(&mut self, _runtime: &Runtime) -> bool {
        true
    }
    pub fn set_condition_handler_invoker(&mut self, invoker: ConditionHandlerInvoker) {
        self.condition_handler_invoker = Some(invoker);
    }
    /// Invoke the runtime callback for a condition handler or restart function.
    ///
    /// `arguments` is the full argument list passed to `handler` (one
    /// condition object for handler-bind handlers, or zero or more
    /// user-supplied values for restart functions).
    ///
    /// # Errors
    /// Returns an object error when no evaluator is active or invocation fails.
    pub fn invoke_condition_handler(
        &mut self,
        handler: Word,
        arguments: &[Word],
    ) -> Result<Word, ObjectError> {
        let Some(invoker) = self.condition_handler_invoker else {
            return Ok(Word::NIL);
        };
        if !self.evaluator_is_active() {
            return Err(ObjectError::Layout);
        }
        invoker(self, handler, arguments)
    }
    /// Return a restricted view of the thread's native and heap operations.
    ///
    /// The view does not expose runtime-error payload mutation or consumption.
    ///
    /// ```compile_fail
    /// let mut context = ncl_object::ThreadContext::new();
    /// let mut payload = None::<()>;
    /// context.thread_access().record_runtime_error_payload(
    ///     ncl_sys::RuntimeErrorSource::Object,
    ///     &mut payload,
    ///     (),
    /// );
    /// ```
    pub const fn thread_access(&mut self) -> ncl_sys::ThreadAccess<'_> {
        ncl_sys::ThreadAccess::new(&mut self.thread)
    }
    /// Mark an object as weak with the requested policy.
    ///
    /// This low-level operation does not validate registration or context movement.
    #[must_use]
    pub fn make_weak(&self, value: Word, weakness: ncl_sys::Weakness) -> Word {
        ncl_sys::make_weak(&self.thread, value, weakness)
    }
    /// Read the value slot of a weak object.
    ///
    /// This low-level operation does not validate registration or context movement.
    #[must_use]
    pub fn weak_value(&self, value: Word) -> Word {
        ncl_sys::weak_value(&self.thread, value)
    }
    pub(crate) const fn require_registered(&self) -> Result<(), ObjectError> {
        if !self.registered {
            return Err(ObjectError::Storage(StorageCondition::ThreadNotRegistered));
        }
        Ok(())
    }
}

/// Unregister the context from its heap.
///
/// The context's `Arc` keeps the heap alive, but root slots owned by `Runtime`
/// must also remain valid until registered contexts stop collecting from it.
/// Therefore the `Runtime` must outlive every registered `ThreadContext`.
impl Drop for ThreadContext {
    fn drop(&mut self) {
        if self.registered {
            let _ = self.condition_handler_root.take();
            let _ = self.pending_condition_root.take();
            ncl_sys::unregister_thread(&self.thread);
            self.registered = false;
        }
    }
}
impl Default for ThreadContext {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "context_tests.rs"]
mod tests;
