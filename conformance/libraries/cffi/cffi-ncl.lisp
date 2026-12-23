;;;; -*- Mode: lisp; indent-tabs-mode: nil -*-
;;;
;;; cffi-ncl.lisp --- CFFI-SYS implementation for NCL.
;;;
;;; NCL has no foreign function interface yet.  Pointer arithmetic, type
;;; layout and SAP access are implemented; everything that needs libraries,
;;; calls, callbacks or allocation signals an error.

(in-package #:cffi-sys)

;;;# Mis-features

(eval-when (:compile-toplevel :load-toplevel :execute)
  (pushnew 'no-foreign-funcall *features*))

(defun %unsupported (operation)
  (error "CFFI on NCL does not support ~A." operation))

;;;# Symbol Case

(defun canonicalize-symbol-name-case (name)
  (declare (string name))
  (string-upcase name))

;;;# Pointers

(defstruct (foreign-pointer (:constructor %make-foreign-pointer (address)))
  (address 0 :type (unsigned-byte 64)))

(defun pointerp (ptr)
  "Return true if PTR is a foreign pointer."
  (foreign-pointer-p ptr))

(defun make-pointer (address)
  "Return a pointer pointing to ADDRESS."
  (check-type address (unsigned-byte 64))
  (%make-foreign-pointer address))

(defun pointer-address (ptr)
  "Return the address pointed to by PTR."
  (check-type ptr foreign-pointer)
  (foreign-pointer-address ptr))

(defun pointer-eq (ptr1 ptr2)
  "Return true if PTR1 and PTR2 point to the same address."
  (= (pointer-address ptr1) (pointer-address ptr2)))

(defun null-pointer ()
  "Construct and return a null pointer."
  (%make-foreign-pointer 0))

(defun null-pointer-p (ptr)
  "Test if PTR is a null pointer."
  (zerop (pointer-address ptr)))

(defun inc-pointer (ptr offset)
  "Return a pointer OFFSET bytes past PTR."
  (%make-foreign-pointer (ldb (byte 64 0) (+ (pointer-address ptr) offset))))

;;;# Allocation

(defun %foreign-alloc (size)
  "Signal an error: NCL cannot allocate foreign memory."
  (declare (ignore size))
  (%unsupported "foreign memory allocation"))

(defun foreign-free (ptr)
  "Signal an error: NCL cannot allocate foreign memory."
  (declare (ignore ptr))
  (%unsupported "foreign memory allocation"))

(defmacro with-foreign-pointer ((var size &optional size-var) &body body)
  "Bind VAR to SIZE bytes of foreign memory during BODY."
  (unless size-var
    (setf size-var (gensym "SIZE")))
  `(let* ((,size-var ,size)
          (,var (%foreign-alloc ,size-var)))
     (unwind-protect
          (progn ,@body)
       (foreign-free ,var))))

;;;# Shareable Vectors

(defun make-shareable-byte-vector (size)
  "Create a Lisp vector of SIZE bytes."
  (make-array size :element-type '(unsigned-byte 8)))

(defmacro with-pointer-to-vector-data ((ptr-var vector) &body body)
  "Signal an error: NCL cannot expose the data of a Lisp vector."
  (declare (ignore ptr-var vector body))
  `(%unsupported "pointers to Lisp vector data"))

;;;# Type Operations
;;;
;;; NCL runs on 64-bit Unix only, where these follow the LP64 data model.

(defun %foreign-type-size (type-keyword)
  "Return the size in bytes of a foreign type."
  (ecase type-keyword
    ((:char :unsigned-char) 1)
    ((:short :unsigned-short) 2)
    ((:int :unsigned-int :float) 4)
    ((:long :unsigned-long :long-long :unsigned-long-long :double :pointer) 8)))

(defun %foreign-type-alignment (type-keyword)
  "Return the alignment in bytes of a foreign type."
  (%foreign-type-size type-keyword))

;;;# Dereferencing
;;;
;;; NCL-FFI rejects an address outside the memory that the runtime tracks.

(defun %mem-ref (ptr type &optional (offset 0))
  "Dereference an object of TYPE at OFFSET bytes from PTR."
  (let ((address (pointer-address ptr)))
    (ecase type
      (:char (ncl-ffi::signed-sap-ref-8 address offset))
      (:unsigned-char (ncl-ffi::sap-ref-8 address offset))
      (:short (ncl-ffi::signed-sap-ref-16 address offset))
      (:unsigned-short (ncl-ffi::sap-ref-16 address offset))
      (:int (ncl-ffi::signed-sap-ref-32 address offset))
      (:unsigned-int (ncl-ffi::sap-ref-32 address offset))
      ((:long :long-long) (ncl-ffi::signed-sap-ref-64 address offset))
      ((:unsigned-long :unsigned-long-long) (ncl-ffi::sap-ref-64 address offset))
      (:float (ncl-ffi::sap-ref-single address offset))
      (:double (ncl-ffi::sap-ref-double address offset))
      (:pointer (make-pointer (ncl-ffi::sap-ref-sap address offset))))))

(defun %mem-set (value ptr type &optional (offset 0))
  "Set an object of TYPE at OFFSET bytes from PTR."
  (let ((address (pointer-address ptr)))
    (ecase type
      (:char (setf (ncl-ffi::signed-sap-ref-8 address offset) value))
      (:unsigned-char (setf (ncl-ffi::sap-ref-8 address offset) value))
      (:short (setf (ncl-ffi::signed-sap-ref-16 address offset) value))
      (:unsigned-short (setf (ncl-ffi::sap-ref-16 address offset) value))
      (:int (setf (ncl-ffi::signed-sap-ref-32 address offset) value))
      (:unsigned-int (setf (ncl-ffi::sap-ref-32 address offset) value))
      ((:long :long-long)
       (setf (ncl-ffi::signed-sap-ref-64 address offset) value))
      ((:unsigned-long :unsigned-long-long)
       (setf (ncl-ffi::sap-ref-64 address offset) value))
      (:float (setf (ncl-ffi::sap-ref-single address offset) value))
      (:double (setf (ncl-ffi::sap-ref-double address offset) value))
      (:pointer
       (setf (ncl-ffi::sap-ref-sap address offset) (pointer-address value)))))
  value)

;;;# Calling Foreign Functions
;;;
;;; These expand into a run-time error so that code containing DEFCFUN loads.

(defmacro %foreign-funcall (name args &key library convention)
  "Signal an error: NCL cannot call foreign functions."
  (declare (ignore name args library convention))
  `(%unsupported "foreign function calls"))

(defmacro %foreign-funcall-pointer (ptr args &key convention)
  "Signal an error: NCL cannot call foreign functions."
  (declare (ignore ptr args convention))
  `(%unsupported "foreign function calls"))

;;;# Foreign Libraries

(defun %load-foreign-library (name path)
  "Signal an error: NCL cannot load foreign libraries."
  (declare (ignore name path))
  (%unsupported "loading foreign libraries"))

(defun %close-foreign-library (handle)
  "Signal an error: NCL cannot load foreign libraries."
  (declare (ignore handle))
  (%unsupported "loading foreign libraries"))

(defun %foreign-symbol-pointer (name library)
  "Signal an error: NCL cannot look up foreign symbols."
  (declare (ignore name library))
  (%unsupported "foreign symbol lookup"))

(defun native-namestring (pathname)
  (namestring pathname))

;;;# Callbacks

(defmacro %defcallback (name rettype arg-names arg-types body &key convention)
  "Signal an error: NCL cannot create callbacks."
  (declare (ignore name rettype arg-names arg-types body convention))
  `(%unsupported "callbacks"))

(defun %callback (name)
  (declare (ignore name))
  (%unsupported "callbacks"))
