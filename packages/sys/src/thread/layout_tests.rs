use super::*;

#[test]
fn layout_matches_c_struct_offsets() {
    let thread = Thread::new();
    let layout = thread_layout();
    assert_eq!(layout.tlab_bump, std::mem::offset_of!(Thread, tlab_bump));
    assert_eq!(layout.tlab_limit, std::mem::offset_of!(Thread, tlab_limit));
    assert_eq!(
        layout.cons_tlab_bump,
        std::mem::offset_of!(Thread, cons_tlab_bump)
    );
    assert_eq!(
        layout.cons_tlab_limit,
        std::mem::offset_of!(Thread, cons_tlab_limit)
    );
    assert_eq!(
        layout.safepoint_request,
        std::mem::offset_of!(Thread, safepoint_request)
    );
    assert_eq!(layout.pending, std::mem::offset_of!(Thread, pending));
    assert_eq!(layout.mv, std::mem::offset_of!(Thread, mv));
    assert_eq!(layout.handler, std::mem::offset_of!(Thread, handler));
    assert_eq!(layout.cleanup, std::mem::offset_of!(Thread, cleanup));
    assert_eq!(layout.catch, std::mem::offset_of!(Thread, catch));
    assert_eq!(layout.mv_count, std::mem::offset_of!(Thread, mv_count));
    assert_eq!(
        layout.runtime_error_flags,
        std::mem::offset_of!(Thread, runtime_error_flags)
    );
    assert_eq!(
        layout.stack_limit,
        std::mem::offset_of!(Thread, stack_limit)
    );
    assert_eq!(
        layout.runtime_error_flags + 8,
        std::mem::offset_of!(Thread, stack_scan_start)
    );
    assert_eq!(
        std::mem::offset_of!(Thread, gc_state) + std::mem::size_of_val(&thread.gc_state),
        std::mem::size_of::<Thread>()
    );
}

#[test]
fn machine_visible_fields_are_aligned_single_words() {
    let thread = Thread::new();
    let layout = thread_layout();
    let fields = [
        (layout.tlab_bump, std::mem::size_of_val(&thread.tlab_bump)),
        (layout.tlab_limit, std::mem::size_of_val(&thread.tlab_limit)),
        (
            layout.cons_tlab_bump,
            std::mem::size_of_val(&thread.cons_tlab_bump),
        ),
        (
            layout.cons_tlab_limit,
            std::mem::size_of_val(&thread.cons_tlab_limit),
        ),
        (
            layout.safepoint_request,
            std::mem::size_of_val(&thread.safepoint_request),
        ),
        (layout.pending, std::mem::size_of_val(&thread.pending)),
        (
            layout.stack_limit,
            std::mem::size_of_val(&thread.stack_limit),
        ),
        (layout.handler, std::mem::size_of_val(&thread.handler)),
        (layout.cleanup, std::mem::size_of_val(&thread.cleanup)),
        (layout.catch, std::mem::size_of_val(&thread.catch)),
        (layout.mv_count, std::mem::size_of_val(&thread.mv_count)),
        (
            layout.runtime_error_flags,
            std::mem::size_of_val(&thread.runtime_error_flags),
        ),
    ];
    for (offset, size) in fields {
        assert_eq!(offset % 8, 0);
        assert_eq!(size, 8);
    }
    assert_eq!(layout.mv % 8, 0);
    assert_eq!(
        std::mem::size_of::<[Word; MULTIPLE_VALUE_AREA_WORDS]>(),
        MULTIPLE_VALUE_AREA_WORDS * 8
    );
}

#[test]
fn setting_cons_tlab_preserves_header_tlab() {
    for (bump, limit) in [(0, 0), (8, 64), (64, 64)] {
        let mut thread = Thread::new();
        crate::set_tlab(&mut thread, 12, 48);
        thread.cons_tlab_start = Some(std::ptr::NonNull::dangling());
        thread.cons_tlab_page = Some(1);
        crate::set_cons_tlab(&mut thread, bump, limit);
        assert_eq!(
            (thread.cons_tlab_bump, thread.cons_tlab_limit),
            (bump, limit)
        );
        assert_eq!((thread.tlab_bump, thread.tlab_limit), (12, 48));
        assert!(thread.cons_tlab_start.is_none());
        assert!(thread.cons_tlab_page.is_none());
    }
}

#[test]
fn an_unknown_stack_floor_leaves_recursion_unchecked() {
    let mut thread = Thread::new();
    thread.set_stack_floor(0);
    thread.lower_stack_limit();
    assert_eq!(thread.stack_limit(), 0);
    assert!(!Thread::stack_is_below(thread.stack_limit()));
}
