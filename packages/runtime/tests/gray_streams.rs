//! The NCL-GRAY protocol classes and generic functions exist after boot.
use ncl_runtime::Runtime;

#[test]
fn gray_protocol_accepts_user_stream_classes() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass probe-output (ncl-gray:fundamental-character-output-stream)
                  ((written :initform nil :accessor written)))
                (defmethod ncl-gray:stream-write-char ((stream probe-output) character)
                  (push character (written stream))
                  character)
                1)",
        "(let ((stream (make-instance 'probe-output)))
           (if (and (eql (ncl-gray:stream-write-char stream #\\a) #\\a)
                (equal (written stream) '(#\\a))
                (typep stream 'ncl-gray:fundamental-stream)
                (typep stream 'ncl-gray:fundamental-output-stream))
               1
               0))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
}
