use super::Runtime;

#[test]
fn gray_listen_reloads_the_stream_after_full_collection() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"(progn
      (defclass movable-listen-input (ncl-gray:fundamental-character-input-stream) ())
      (defmethod ncl-gray:stream-listen ((stream movable-listen-input))
        (gc :full t) t)
      (defmethod ncl-gray:stream-peek-char ((stream movable-listen-input)) #\x)
      1)",
        )
        .unwrap_or_else(|error| panic!("setup: {error}"));
    runtime
        .context
        .thread_access()
        .set_conservative_scan_for_test(false);
    runtime.set_strict_forwarding(true);
    let result = runtime
        .eval("(if (listen (make-concatenated-stream (make-instance 'movable-listen-input))) 1 0)")
        .unwrap_or_else(|error| panic!("listen: {error}"));
    assert_eq!(result.as_fixnum(), Some(1));
}
