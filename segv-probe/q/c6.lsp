(defun g () (error "x")) (defun f (p) (let ((a nil)) (unwind-protect (if p (progn (funcall #'(lambda () (setf a t))) (g)) 3) (print a)) a)) (print (handler-case (f t) (error () :c)))
(format t "~%SURVIVED~%")
