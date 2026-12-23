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

#[test]
fn binary_functions_dispatch_to_gray_streams() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass octets (ncl-gray:fundamental-binary-io-stream) ())
                (defvar *octets* (list 7))
                (defmethod ncl-gray:stream-read-byte ((stream octets))
                  (if *octets* (pop *octets*) :eof))
                (defmethod ncl-gray:stream-write-byte ((stream octets) integer)
                  (push integer *octets*)
                  integer)
                1)",
        "(let ((stream (make-instance 'octets)))
           (if (and (eql (read-byte stream) 7)
                    (eq (read-byte stream nil :done) :done)
                    (eql (write-byte 9 stream) 9)
                    (eql (read-byte stream) 9))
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
fn an_instance_without_gray_methods_signals_an_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defclass bare () ())")
        .unwrap_or_else(|error| panic!("defclass: {error}"));
    for operation in [
        "(read-char stream)",
        "(peek-char nil stream)",
        "(unread-char #\\a stream)",
        "(read-line stream)",
        "(listen stream)",
        "(clear-input stream)",
        "(read-byte stream)",
        "(write-char #\\a stream)",
        "(write-string \"a\" stream)",
        "(write-byte 1 stream)",
        "(terpri stream)",
        "(fresh-line stream)",
        "(finish-output stream)",
        "(force-output stream)",
        "(clear-output stream)",
    ] {
        let source = format!("(let ((stream (make-instance 'bare))) {operation})");
        assert!(runtime.eval(&source).is_err(), "{source}");
    }
}

#[test]
fn composite_streams_and_predicates_accept_gray_streams() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass sink (ncl-gray:fundamental-character-output-stream) ())
                (defvar *log* nil)
                (defmethod ncl-gray:stream-write-char ((stream sink) character)
                  (push character *log*)
                  character)
                (defmethod ncl-gray:stream-clear-output ((stream sink))
                  (push :cleared *log*)
                  nil)
                (defclass whole (ncl-gray:fundamental-character-output-stream) ())
                (defmethod ncl-gray:stream-write-string ((stream whole) string &optional start end)
                  (push (subseq string start end) *log*)
                  string)
                (defmethod ncl-gray:stream-terpri ((stream whole))
                  (push :terpri *log*)
                  nil)
                (defclass source (ncl-gray:fundamental-character-input-stream) ())
                (defvar *pending* (list #\\a #\\b))
                (defmethod ncl-gray:stream-read-char ((stream source))
                  (if *pending* (pop *pending*) :eof))
                (defmethod ncl-gray:stream-unread-char ((stream source) character)
                  (dotimes (i 10000) (cons i i))
                  (push character *pending*)
                  nil)
                (defmethod ncl-gray:stream-listen ((stream source)) nil)
                (defmethod ncl-gray:stream-clear-input ((stream source))
                  (setq *pending* nil))
                1)",
        "(let ((stream (make-instance 'whole)))
           (write-line \"xyz\" stream :start 1)
           (if (equal (reverse *log*) '(\"yz\" :terpri)) 1 0))",
        "(let ((out (make-broadcast-stream (make-instance 'sink))))
           (setq *log* nil)
           (write-string \"hi\" out)
           (clear-output out)
           (if (equal (reverse *log*) '(#\\h #\\i :cleared)) 1 0))",
        "(let* ((copy (make-string-output-stream))
                (echo (make-echo-stream (make-instance 'source) copy)))
           (if (and (not (listen echo))
                    (eql (read-char echo) #\\a)
                    (null (unread-char #\\a echo))
                    (eql (read-char echo) #\\a)
                    (equal (get-output-stream-string copy) \"a\")
                    (progn (clear-input echo) (eq (read-char echo nil :done) :done)))
               1
               0))",
        "(let ((in (make-instance 'source))
               (out (make-instance 'sink)))
           (if (and (streamp in) (input-stream-p in) (not (output-stream-p in))
                    (streamp out) (output-stream-p out) (not (input-stream-p out))
                    (streamp (make-two-way-stream in out))
                    (streamp (make-concatenated-stream in)))
               1
               0))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
}
