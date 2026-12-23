(defclass ncl-gray::fundamental-stream () ((ncl-gray::%open :initform t)))
(defclass ncl-gray::fundamental-input-stream (ncl-gray::fundamental-stream) ())
(defclass ncl-gray::fundamental-output-stream (ncl-gray::fundamental-stream) ())
(defclass ncl-gray::fundamental-io-stream (ncl-gray::fundamental-input-stream ncl-gray::fundamental-output-stream) ())
(defclass ncl-gray::fundamental-character-stream (ncl-gray::fundamental-stream) ())
(defclass ncl-gray::fundamental-binary-stream (ncl-gray::fundamental-stream) ())
(defclass ncl-gray::fundamental-character-input-stream (ncl-gray::fundamental-input-stream ncl-gray::fundamental-character-stream) ())
(defclass ncl-gray::fundamental-character-output-stream (ncl-gray::fundamental-output-stream ncl-gray::fundamental-character-stream) ())
(defclass ncl-gray::fundamental-binary-input-stream (ncl-gray::fundamental-input-stream ncl-gray::fundamental-binary-stream) ())
(defclass ncl-gray::fundamental-binary-output-stream (ncl-gray::fundamental-output-stream ncl-gray::fundamental-binary-stream) ())
(defclass ncl-gray::fundamental-character-io-stream (ncl-gray::fundamental-character-input-stream ncl-gray::fundamental-character-output-stream) ())
(defclass ncl-gray::fundamental-binary-io-stream (ncl-gray::fundamental-binary-input-stream ncl-gray::fundamental-binary-output-stream) ())

(defgeneric ncl-gray::stream-read-char (stream))
(defgeneric ncl-gray::stream-unread-char (stream character))
(defgeneric ncl-gray::stream-read-char-no-hang (stream))
(defgeneric ncl-gray::stream-peek-char (stream))
(defgeneric ncl-gray::stream-listen (stream))
(defgeneric ncl-gray::stream-read-line (stream))
(defgeneric ncl-gray::stream-clear-input (stream))
(defgeneric ncl-gray::stream-write-char (stream character))
(defgeneric ncl-gray::stream-line-column (stream))
(defgeneric ncl-gray::stream-start-line-p (stream))
(defgeneric ncl-gray::stream-write-string (stream string &optional start end))
(defgeneric ncl-gray::stream-terpri (stream))
(defgeneric ncl-gray::stream-fresh-line (stream))
(defgeneric ncl-gray::stream-finish-output (stream))
(defgeneric ncl-gray::stream-force-output (stream))
(defgeneric ncl-gray::stream-clear-output (stream))
(defgeneric ncl-gray::stream-advance-to-column (stream column))
(defgeneric ncl-gray::stream-read-byte (stream))
(defgeneric ncl-gray::stream-write-byte (stream integer))
(defgeneric ncl-gray::stream-read-sequence (stream sequence start end))
(defgeneric ncl-gray::stream-write-sequence (stream sequence start end))
(defgeneric ncl-gray::stream-file-position (stream &optional position))

(defmethod ncl-gray::stream-peek-char ((stream ncl-gray::fundamental-character-input-stream))
  (let ((character (ncl-gray::stream-read-char stream)))
    (if (not (eq character :eof))
        (ncl-gray::stream-unread-char stream character))
    character))

(defmethod ncl-gray::stream-listen ((stream ncl-gray::fundamental-character-input-stream))
  (not (eq (ncl-gray::stream-peek-char stream) :eof)))

(defmethod ncl-gray::stream-clear-input ((stream ncl-gray::fundamental-input-stream))
  nil)

(defmethod ncl-gray::stream-line-column ((stream ncl-gray::fundamental-character-output-stream))
  nil)

(defmethod ncl-gray::stream-start-line-p ((stream ncl-gray::fundamental-character-output-stream))
  (eql (ncl-gray::stream-line-column stream) 0))

(defmethod ncl-gray::stream-fresh-line ((stream ncl-gray::fundamental-character-output-stream))
  (if (ncl-gray::stream-start-line-p stream)
      nil
      (progn (ncl-gray::stream-write-char stream #\Newline) t)))

(defmethod ncl-gray::stream-finish-output ((stream ncl-gray::fundamental-output-stream))
  nil)

(defmethod ncl-gray::stream-force-output ((stream ncl-gray::fundamental-output-stream))
  nil)

(defmethod ncl-gray::stream-clear-output ((stream ncl-gray::fundamental-output-stream))
  nil)

(defmethod ncl-gray::stream-write-string
    ((stream ncl-gray::fundamental-character-output-stream) string &optional start end)
  (do ((index (or start 0) (+ index 1)))
      ((>= index (or end (length string))) string)
    (ncl-gray::stream-write-char stream (char string index))))

(defmethod ncl-gray::stream-terpri ((stream ncl-gray::fundamental-character-output-stream))
  (ncl-gray::stream-write-char stream #\Newline)
  nil)

(defgeneric ncl-gray::%streamp (object))
(defmethod ncl-gray::%streamp ((object t)) nil)
(defmethod ncl-gray::%streamp ((object ncl-gray::fundamental-stream)) t)
(defgeneric ncl-gray::%input-stream-p (stream))
(defmethod ncl-gray::%input-stream-p ((stream ncl-gray::fundamental-stream)) nil)
(defmethod ncl-gray::%input-stream-p ((stream ncl-gray::fundamental-input-stream)) t)
(defgeneric ncl-gray::%output-stream-p (stream))
(defmethod ncl-gray::%output-stream-p ((stream ncl-gray::fundamental-stream)) nil)
(defmethod ncl-gray::%output-stream-p ((stream ncl-gray::fundamental-output-stream)) t)

(defmethod ncl-gray::stream-read-char-no-hang
    ((stream ncl-gray::fundamental-character-input-stream))
  (ncl-gray::stream-read-char stream))

(defmethod ncl-gray::stream-read-line ((stream ncl-gray::fundamental-character-input-stream))
  (let ((characters nil)
        (end nil))
    (do ((character (ncl-gray::stream-read-char stream)
                    (ncl-gray::stream-read-char stream)))
        ((or (eq character :eof) (eql character #\Newline))
         (setq end (eq character :eof)))
      (push character characters))
    (values (coerce (reverse characters) 'string) end)))

(defmethod ncl-gray::stream-read-sequence
    ((stream ncl-gray::fundamental-input-stream) sequence start end)
  (let ((index start)
        (tail (if (listp sequence) (nthcdr start sequence) nil)))
    (do ((value nil))
        ((or (>= index end) (eq value :eof)) index)
      (setq value (if (typep stream 'ncl-gray::fundamental-binary-stream)
                      (ncl-gray::stream-read-byte stream)
                      (ncl-gray::stream-read-char stream)))
      (if (not (eq value :eof))
          (progn (if (listp sequence)
                     (progn (rplaca tail value)
                            (setq tail (cdr tail)))
                     (setf (aref sequence index) value))
                 (setq index (+ index 1)))))))

(defmethod ncl-gray::stream-write-sequence
    ((stream ncl-gray::fundamental-output-stream) sequence start end)
  (do ((index start (+ index 1))
       (tail (if (listp sequence) (nthcdr start sequence) nil) (cdr tail)))
      ((>= index end) sequence)
    (let ((value (if (listp sequence) (car tail) (aref sequence index))))
      (if (characterp value)
          (ncl-gray::stream-write-char stream value)
          (ncl-gray::stream-write-byte stream value)))))

(defmethod ncl-gray::stream-file-position
    ((stream ncl-gray::fundamental-stream) &optional position)
  nil)

(defmethod ncl-gray::stream-advance-to-column
    ((stream ncl-gray::fundamental-character-output-stream) column)
  (let ((current (ncl-gray::stream-line-column stream)))
    (if current
        (progn (dotimes (i (- column current))
                 (ncl-gray::stream-write-char stream #\Space))
               t)
        nil)))

(defgeneric ncl-gray::%close (stream))
(defmethod ncl-gray::%close ((stream ncl-gray::fundamental-stream))
  (setf (slot-value stream 'ncl-gray::%open) nil)
  t)
(defgeneric ncl-gray::%open-stream-p (stream))
(defmethod ncl-gray::%open-stream-p ((stream ncl-gray::fundamental-stream))
  (slot-value stream 'ncl-gray::%open))
(defgeneric ncl-gray::%element-type (stream))
(defmethod ncl-gray::%element-type ((stream ncl-gray::fundamental-stream))
  'character)
(defmethod ncl-gray::%element-type ((stream ncl-gray::fundamental-binary-stream))
  '(unsigned-byte 8))

(export '(ncl-gray::fundamental-stream
          ncl-gray::fundamental-input-stream
          ncl-gray::fundamental-output-stream
          ncl-gray::fundamental-io-stream
          ncl-gray::fundamental-character-stream
          ncl-gray::fundamental-binary-stream
          ncl-gray::fundamental-character-input-stream
          ncl-gray::fundamental-character-output-stream
          ncl-gray::fundamental-binary-input-stream
          ncl-gray::fundamental-binary-output-stream
          ncl-gray::fundamental-character-io-stream
          ncl-gray::fundamental-binary-io-stream
          ncl-gray::stream-read-char
          ncl-gray::stream-unread-char
          ncl-gray::stream-read-char-no-hang
          ncl-gray::stream-peek-char
          ncl-gray::stream-listen
          ncl-gray::stream-read-line
          ncl-gray::stream-clear-input
          ncl-gray::stream-write-char
          ncl-gray::stream-line-column
          ncl-gray::stream-start-line-p
          ncl-gray::stream-write-string
          ncl-gray::stream-terpri
          ncl-gray::stream-fresh-line
          ncl-gray::stream-finish-output
          ncl-gray::stream-force-output
          ncl-gray::stream-clear-output
          ncl-gray::stream-advance-to-column
          ncl-gray::stream-read-byte
          ncl-gray::stream-write-byte
          ncl-gray::stream-read-sequence
          ncl-gray::stream-write-sequence
          ncl-gray::stream-file-position)
        "NCL-GRAY")
