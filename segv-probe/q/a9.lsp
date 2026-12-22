(defun f (p) (let ((a nil)) (catch (quote b) (if p (funcall #'(lambda () (setf a t) (throw (quote b) nil))) 3)) a)) (print (f nil)) (print (f t))
(format t "~%SURVIVED~%")
