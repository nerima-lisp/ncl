//! The NCL-GRAY protocol classes and generic functions exist after boot.
use ncl_runtime::Runtime;

#[test]
fn gray_protocol_accepts_user_stream_classes() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass probe-output (ncl-gray:fundamental-character-output-stream) ())
                (defvar *written* nil)
                (defmethod ncl-gray:stream-write-char ((stream probe-output) character)
                  (push character *written*)
                  character)
                1)",
        "(let ((stream (make-instance 'probe-output)))
           (if (and (eql (ncl-gray:stream-write-char stream #\\a) #\\a)
                (equal *written* '(#\\a))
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

#[test]
fn standard_functions_dispatch_to_gray_streams() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass collector (ncl-gray:fundamental-character-output-stream) ())
                (defvar *collected* nil)
                (defmethod ncl-gray:stream-write-char ((stream collector) character)
                  (push character *collected*)
                  character)
                (defclass source (ncl-gray:fundamental-character-input-stream) ())
                (defvar *pending* (list #\\a #\\b #\\Newline #\\c))
                (defmethod ncl-gray:stream-read-char ((stream source))
                  (if *pending* (pop *pending*) :eof))
                (defmethod ncl-gray:stream-unread-char ((stream source) character)
                  (push character *pending*)
                  nil)
                1)",
        "(let ((out (make-instance 'collector)))
           (write-char #\\x out)
           (write-string \"yz\" out)
           (terpri out)
           (fresh-line out)
           (finish-output out)
           (force-output out)
           (clear-output out)
           (if (equal (reverse *collected*) '(#\\x #\\y #\\z #\\Newline #\\Newline)) 1 0))",
        "(let ((in (make-instance 'source)))
           (if (and (eql (peek-char nil in) #\\a)
                    (listen in)
                    (eql (read-char in) #\\a)
                    (equal (read-line in) \"b\")
                    (eql (read-char in) #\\c)
                    (eq (read-char in nil :done) :done))
               1
               0))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
}
