(defun f (x) (symbol-value x)) (print (handler-case (f nil) (error () :err)))
(format t "~%SURVIVED~%")
