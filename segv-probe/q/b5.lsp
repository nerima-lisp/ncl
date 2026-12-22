(defun f (p) (let ((a nil)) (block b (cond (p (funcall #'(lambda () (setf a t) (return-from b nil)))) (t 3))) a)) (print (f t))
(format t "~%SURVIVED~%")
