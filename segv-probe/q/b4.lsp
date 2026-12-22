(defun f (p) (let ((a nil)) (block b (when p (funcall #'(lambda () (setf a t) (return-from b nil)))) 3) a)) (print (f t))
(format t "~%SURVIVED~%")
