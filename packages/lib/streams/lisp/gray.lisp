(defclass ncl-gray::fundamental-stream () ())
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
