(defun common-lisp:constantly (value)
  (lambda (&rest arguments)
    (declare (ignore arguments))
    value))

(symbol-function 'common-lisp:constantly)
