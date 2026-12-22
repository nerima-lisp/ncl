(defun f (p) (let ((a nil)) (catch 'x (if p (funcall #'(lambda () (setf a t) (throw 'x nil))) 3)) a)) (print (f t))
(format t "~%SURVIVED~%")
