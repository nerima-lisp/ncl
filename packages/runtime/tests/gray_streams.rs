//! Standard stream functions and user classes work through the NCL-GRAY protocol.
use ncl_runtime::Runtime;

#[test]
fn gray_malformed_results_and_method_failures_are_reported() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r#"(progn
      (defclass coverage-gray (ncl-gray:fundamental-character-input-stream) ())
      (defclass coverage-non-gray () ())
      (defvar *coverage-source* nil)
      (defvar *coverage-peek* 7)
      (defvar *coverage-read* :error)
      (defvar *coverage-line* :error)
      (defvar *coverage-target* nil)
      (defmethod ncl-gray:stream-peek-char ((stream coverage-gray))
        (setq *coverage-source* :peek) *coverage-peek*)
      (defmethod ncl-gray:stream-read-char ((stream coverage-gray))
        (setq *coverage-source* :read)
        (if (eq *coverage-read* :error) (error "read") *coverage-read*))
      (defmethod ncl-gray:stream-read-char-no-hang ((stream coverage-gray))
        (setq *coverage-source* :no-hang) (error "no hang"))
      (defmethod ncl-gray:stream-read-line ((stream coverage-gray))
        (setq *coverage-source* :line)
        (if (eq *coverage-line* :error) (error "line") (values 7 t)))
      (defmethod ncl-gray:stream-listen ((stream coverage-gray)) nil)
      (let* ((stream (make-instance 'coverage-gray))
             (tw (make-two-way-stream stream (make-string-output-stream)))
             (joined (make-concatenated-stream stream)))
        (flet ((caught (thunk expected)
                 (setq *coverage-source* nil)
                 (and (handler-case (progn (funcall thunk) nil) (error () t))
                      (eq *coverage-source* expected))))
          (if (and
               (caught (lambda () (peek-char nil stream)) :peek)
               (progn (setq *coverage-peek* #\Space)
                      (caught (lambda () (peek-char t stream)) :read))
               (caught (lambda () (read-char-no-hang stream)) :no-hang)
               (caught (lambda () (read-line stream)) :line)
               (progn (setq *coverage-line* :bad)
                      (caught (lambda () (read-line stream)) :line))
               (progn (setq *coverage-read* 7)
                      (caught (lambda () (read-line tw)) :read))
               (null (listen joined))
               (handler-case (progn (file-length stream) nil) (type-error () t))
               (progn (setq *coverage-target* stream)
                      (null (ncl-ext::%stream-pathname
                              (make-synonym-stream '*coverage-target*))))
               (progn (setq *coverage-target* (make-instance 'coverage-non-gray))
                      (handler-case
                          (progn (interactive-stream-p
                                  (make-synonym-stream '*coverage-target*)) nil)
                        (error () t))))
              1 0))))"#;
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}

#[test]
fn gray_input_and_output_method_errors_propagate_through_composites() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r#"(progn
      (defclass failing-input (ncl-gray:fundamental-character-input-stream) ())
      (defclass failing-output (ncl-gray:fundamental-character-output-stream) ())
      (defvar *gray-error-source* nil)
      (defmethod ncl-gray:stream-read-char ((stream failing-input))
        (setq *gray-error-source* :read) (error "read"))
      (defmethod ncl-gray:stream-peek-char ((stream failing-input))
        (setq *gray-error-source* :peek) (error "peek"))
      (defmethod ncl-gray:stream-listen ((stream failing-input))
        (setq *gray-error-source* :listen) (error "listen"))
      (defmethod ncl-gray:stream-clear-input ((stream failing-input))
        (setq *gray-error-source* :clear-input) (error "clear input"))
      (defmethod ncl-gray:stream-write-char ((stream failing-output) character)
        (setq *gray-error-source* :write-char) (error "write"))
      (defmethod ncl-gray:stream-write-string ((stream failing-output) string &optional start end)
        (setq *gray-error-source* :write-string) (error "write string"))
      (defmethod ncl-gray:stream-clear-output ((stream failing-output))
        (setq *gray-error-source* :clear-output) (error "clear output"))
      (defmethod ncl-gray:stream-finish-output ((stream failing-output))
        (setq *gray-error-source* :finish-output) (error "finish output"))
      (defmethod ncl-gray:stream-force-output ((stream failing-output))
        (setq *gray-error-source* :force-output) (error "force output"))
      (let* ((input (make-instance 'failing-input))
             (output (make-instance 'failing-output))
             (two-way (make-two-way-stream input output))
             (concatenated (make-concatenated-stream input))
             (broadcast (make-broadcast-stream output)))
        (flet ((caught (thunk expected)
                 (setq *gray-error-source* nil)
                 (and (handler-case (progn (funcall thunk) nil) (error () t))
                      (eq *gray-error-source* expected))))
          (if (and (caught (lambda () (read-char two-way)) :read)
                   (caught (lambda () (peek-char nil two-way)) :peek)
                   (caught (lambda () (listen input)) :listen)
                   (caught (lambda () (listen concatenated)) :listen)
                   (caught (lambda () (read-char concatenated)) :read)
                   (caught (lambda () (peek-char nil concatenated)) :peek)
                   (caught (lambda () (clear-input input)) :clear-input)
                   (caught (lambda () (write-char #\x two-way)) :write-char)
                   (caught (lambda () (write-string "x" broadcast)) :write-string)
                   (caught (lambda () (clear-output output)) :clear-output)
                   (caught (lambda () (finish-output broadcast)) :finish-output)
                   (caught (lambda () (force-output broadcast)) :force-output))
              1 0))))"#;
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}

#[test]
fn gray_input_distinguishes_no_input_character_and_eof() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r#"(progn
      (defclass no-hang-probe (ncl-gray:fundamental-character-input-stream) ())
      (defvar *no-hang-result* :eof)
      (defmethod ncl-gray:stream-read-char-no-hang ((stream no-hang-probe))
        *no-hang-result*)
      (defmethod ncl-gray:stream-read-line ((stream no-hang-probe))
        (values "" t))
      (let ((stream (make-instance 'no-hang-probe)))
        (if (and (eq (read-char-no-hang stream nil :done) :done)
                 (handler-case (progn (read-char-no-hang stream) nil) (end-of-file () t))
                 (progn (setq *no-hang-result* nil)
                        (null (read-char-no-hang stream nil :done)))
                 (progn (setq *no-hang-result* #\é)
                        (eql (read-char-no-hang stream nil :done) #\é))
                 (equal (multiple-value-list (read-line stream nil :done)) (list :done t))
                 (handler-case (progn (read-line stream) nil) (end-of-file () t)))
            1 0)))"#;
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}

#[test]
fn gray_position_and_close_propagate_method_errors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r#"(progn
      (defclass failing-position (ncl-gray:fundamental-character-input-stream) ())
      (defmethod ncl-gray:stream-file-position ((stream failing-position) &optional position)
        (error "position error"))
      (defmethod ncl-gray::%close ((stream failing-position)) (error "close error"))
      (let ((stream (make-instance 'failing-position)))
        (if (and (handler-case (progn (file-position stream) nil) (error () t))
                 (handler-case (progn (close stream) nil) (error () t)))
            1 0)))"#;
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}

#[test]
fn dotted_sequence_error_preserves_gray_output_state() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r"(progn
      (defclass column-probe (ncl-gray:fundamental-character-output-stream) ())
      (defvar *column-probe-writes* nil)
      (defmethod ncl-gray:stream-line-column ((stream column-probe)) 7)
      (defmethod ncl-gray:stream-write-char ((stream column-probe) character)
        (push character *column-probe-writes*) character)
      (let* ((stream (make-instance 'column-probe))
             (sequence (cons #\a 7))
             (caught (handler-case (progn (write-sequence sequence stream) nil)
                       (type-error () t))))
        (if (and caught (eql (car sequence) #\a) (eql (cdr sequence) 7)
                 (null *column-probe-writes*)
                 (= (ncl-ext::%stream-column stream) 7))
            1 0)))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1));
}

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

#[test]
fn sequence_line_and_state_functions_use_the_gray_protocol() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass chars (ncl-gray:fundamental-character-io-stream) ())
                (defvar *written* nil)
                (defvar *pending* (list #\\a #\\b #\\Newline #\\c #\\d))
                (defmethod ncl-gray:stream-write-char ((stream chars) character)
                  (push character *written*)
                  character)
                (defmethod ncl-gray:stream-read-char ((stream chars))
                  (if *pending* (pop *pending*) :eof))
                (defclass wide (ncl-gray:fundamental-binary-output-stream) ())
                (defmethod ncl-gray:stream-write-byte ((stream wide) integer)
                  (push integer *written*)
                  integer)
                1)",
        "(progn (defvar *stream* (make-instance 'chars))
                (defvar *buffer* (make-array 2 :initial-element #\\z))
                1)",
        "(if (equal (read-line *stream*) \"ab\") 1 0)",
        "(if (eql (read-sequence *buffer* *stream*) 2) 1 0)",
        "(if (and (eql (aref *buffer* 0) #\\c) (eql (aref *buffer* 1) #\\d)) 1 0)",
        "(if (eq (read-line *stream* nil :done) :done) 1 0)",
        "(if (eq (read-char-no-hang *stream* nil :done) :done) 1 0)",
        "(let ((stream (make-instance 'chars)))
           (setq *written* nil)
           (write-sequence (make-array 3 :initial-element #\\q) stream)
           (if (and (equal *written* '(#\\q #\\q #\\q))
                    (null (file-position stream))
                    (eq (stream-element-type stream) 'character)
                    (open-stream-p stream)
                    (not (interactive-stream-p stream))
                    (close stream)
                    (not (open-stream-p stream)))
               1
               0))",
        "(progn (setq *written* nil)
                (write-byte 300 (make-instance 'wide))
                (if (equal *written* '(300)) 1 0))",
        "(let ((out (make-string-output-stream)))
           (write-sequence (make-array 3 :element-type 'character :initial-element #\\a) out)
           (write-sequence (make-array 4 :element-type 'character :fill-pointer 2
                                         :initial-element #\\z)
                           out)
           (write-sequence (list #\\x #\\y #\\w) out :start 1)
           (if (equal (get-output-stream-string out) \"aaazzyw\") 1 0))",
        "(let ((in (make-string-input-stream \"abcdef\" 2)))
           (if (and (eql (file-position in) 0)
                    (file-position in 2)
                    (eql (read-char in) #\\e)
                    (file-position in :start)
                    (eql (read-char in) #\\c)
                    (file-position in :end)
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
fn a_composite_stream_that_contains_itself_signals_an_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defvar *loop* (make-string-output-stream))")
        .unwrap_or_else(|error| panic!("defvar: {error}"));
    runtime
        .eval("(setq *loop* (make-broadcast-stream (make-synonym-stream '*loop*)))")
        .unwrap_or_else(|error| panic!("setq: {error}"));
    assert!(runtime.eval("(write-char #\\a *loop*)").is_err());
}

#[test]
fn gray_sequence_functions_accept_make_array_arrays_and_lists() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass octets (ncl-gray:fundamental-binary-io-stream) ())
                (defvar *written* nil)
                (defvar *next* 0)
                (defmethod ncl-gray:stream-write-byte ((stream octets) integer)
                  (push integer *written*)
                  integer)
                (defmethod ncl-gray:stream-read-byte ((stream octets))
                  (if (< *next* 3) (setq *next* (+ *next* 1)) :eof))
                (defvar *stream* (make-instance 'octets))
                1)",
        "(progn (write-sequence (make-array 3 :element-type '(unsigned-byte 8)
                                              :initial-element 7)
                                *stream*)
                (write-sequence (make-array 3 :fill-pointer 1 :initial-element 8) *stream*)
                (write-sequence (list 1 2 3) *stream* :start 1)
                (if (equal *written* '(3 2 8 7 7 7)) 1 0))",
        "(let ((buffer (make-array 4 :element-type '(unsigned-byte 8) :initial-element 0)))
           (if (and (eql (read-sequence buffer *stream*) 3)
                    (eql (aref buffer 0) 1)
                    (eql (aref buffer 2) 3))
               1 0))",
        "(let ((buffer (list 0 0 0 0)))
           (setq *next* 0)
           (if (and (eql (read-sequence buffer *stream* :start 1) 4)
                    (equal buffer '(0 1 2 3)))
               1 0))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
}

#[test]
fn gray_write_sequence_writes_every_element_of_a_long_string_in_order() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(progn (defclass sink (ncl-gray:fundamental-character-output-stream) ())
                (defvar *count* 0)
                (defvar *last* nil)
                (defmethod ncl-gray:stream-write-char ((stream sink) character)
                  (setq *count* (+ *count* 1))
                  (setq *last* character)
                  character)
                (defvar *text* (make-string 16000 :initial-element #\\a))
                (setf (aref *text* 15999) #\\z)
                1)",
        "(progn (write-sequence *text* (make-instance 'sink))
                (if (and (eql *count* 16000) (eql *last* #\\z)) 1 0))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
}

#[test]
fn composite_streams_are_instances_of_their_own_classes() {
    for (stream, class) in [
        ("(make-broadcast-stream)", "broadcast-stream"),
        ("(make-concatenated-stream)", "concatenated-stream"),
        (
            "(make-echo-stream (make-string-input-stream \"a\") (make-string-output-stream))",
            "echo-stream",
        ),
        ("(make-synonym-stream '*standard-input*)", "synonym-stream"),
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        let source = format!(
            "(let ((stream {stream}))
               (list (eq (class-of stream) (find-class '{class}))
                     (typep stream '{class})
                     (typep stream 'stream)
                     (typep stream 'file-stream)
                     (progn (close stream) (typep stream '{class}))))"
        );
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), "(T T T NIL T)", "{source}");
    }
}

#[test]
fn concatenated_gray_listen_keeps_stream_alive_during_gc() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = r"(progn
      (defclass gc-listen-input (ncl-gray:fundamental-character-input-stream) ())
      (defmethod ncl-gray:stream-listen ((stream gc-listen-input))
        (gc :full t) t)
      (defmethod ncl-gray:stream-peek-char ((stream gc-listen-input)) #\x)
      1)";
    runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("setup: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let result = runtime
        .eval("(if (listen (make-concatenated-stream (make-instance 'gc-listen-input))) 1 0)")
        .unwrap_or_else(|error| panic!("listen: {error}"));
    assert_eq!(result.as_fixnum(), Some(1));
}
