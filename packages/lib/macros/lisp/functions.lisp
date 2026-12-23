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

(defmacro common-lisp:with-slots (slots instance &body body)
  (let ((object (gensym "INSTANCE")))
    `(let ((,object ,instance))
       (symbol-macrolet
           ,(mapcar (lambda (entry)
                      (let ((variable (if (consp entry) (car entry) entry))
                            (slot (if (consp entry) (car (cdr entry)) entry)))
                        (list variable (list 'slot-value object (list 'quote slot)))))
                    slots)
         ,@body))))

(defmacro common-lisp:with-accessors (accessors instance &body body)
  (let ((object (gensym "INSTANCE")))
    `(let ((,object ,instance))
       (symbol-macrolet
           ,(mapcar (lambda (entry)
                      (list (car entry) (list (car (cdr entry)) object)))
                    accessors)
         ,@body))))

(symbol-function 'common-lisp:constantly)
