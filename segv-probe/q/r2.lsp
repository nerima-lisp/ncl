(defvar *vals* '(nil))
(defvar *ce* t)
(defun f (form)
    (let* ((aborted nil) r)
      (block aborted
        (setf r
              (flet ((%do () (multiple-value-list (eval form))))
               (if *ce* (handler-bind
                     ((style-warning #'(lambda (c) (muffle-warning c)))
                      (error #'(lambda (c)
                                 (setf aborted t)
                                 (setf r (list c))
                                 (return-from aborted nil))))
                      (%do)) (%do)))))
      (or aborted (not (equal r *vals*)))))
(print (f '(+ 1 2)))
(print (f '(error "x")))
(format t "~%SURVIVED~%")
