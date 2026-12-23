;;;; -*- Mode: Lisp; indent-tabs-mode: nil -*-
;;;
;;; --- NCL implementation
;;;
;;; The NCL garbage collector moves objects and has no pinning, so no vector
;;; can be given a stable foreign address.

(in-package :static-vectors)

(defun unsupported ()
  (error "Static vectors are not supported on this implementation."))

(defun fill-foreign-memory (pointer length value)
  "Fill LENGTH octets in foreign memory area POINTER with VALUE."
  (dotimes (i length)
    (setf (mem-ref pointer :unsigned-char i) (ldb (byte 8 0) value)))
  pointer)

(defun replace-foreign-memory (dst-ptr src-ptr length)
  "Copy LENGTH octets from foreign memory area SRC-PTR to DST-PTR."
  (dotimes (i length)
    (setf (mem-ref dst-ptr :unsigned-char i)
          (mem-ref src-ptr :unsigned-char i)))
  dst-ptr)

(defun %allocate-static-vector (length element-type)
  (declare (ignore length element-type))
  (unsupported))

(defun static-vector-address (vector)
  "Signal an error: NCL has no static vectors."
  (declare (ignore vector))
  (unsupported))

(defun static-vector-pointer (vector &key (offset 0))
  "Signal an error: NCL has no static vectors."
  (declare (ignore vector offset))
  (unsupported))

(defun free-static-vector (vector)
  "Signal an error: NCL has no static vectors."
  (declare (ignore vector))
  (unsupported))

(defmacro with-static-vector ((var length &rest args
                               &key (element-type ''(unsigned-byte 8))
                                 initial-contents initial-element)
                              &body body &environment env)
  "Bind VAR to a static vector of length LENGTH and execute BODY
within its dynamic extent. The vector is freed upon exit."
  (declare (ignorable element-type initial-contents initial-element))
  (multiple-value-bind (real-element-type length type-spec)
      (canonicalize-args env element-type length)
    (let ((args (copy-list args)))
      (remf args :element-type)
      `(let ((,var (make-static-vector ,length ,@args
                                       :element-type ,real-element-type)))
         (declare (type ,type-spec ,var))
         (unwind-protect
              (locally ,@body)
           (when ,var (free-static-vector ,var)))))))
