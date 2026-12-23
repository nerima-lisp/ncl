(defun common-lisp:complement (function)
  (lambda (&rest arguments)
    (not (apply function arguments))))

(defun common-lisp:constantly (value)
  (lambda (&rest arguments)
    (declare (ignore arguments))
    value))

(defmacro common-lisp:with-compilation-unit ((&rest options) &body body)
  `(progn
     ,@(loop for (nil value) on options by #'cddr collect value)
     (progn ,@body)))

(symbol-function 'common-lisp:constantly)
