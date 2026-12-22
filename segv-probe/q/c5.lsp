(defun f (p) (let ((a nil)) (unwind-protect (if p (funcall #'(lambda () (setf a t))) 3) (print a)) a)) (print (f t))
(format t "~%SURVIVED~%")
