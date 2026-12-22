(defun f (p) (let ((a nil)) (block b (if p (funcall #'(lambda () (setf a t) (return-from b nil))) (print 3))) a)) (print (f nil)) (print (f t))
(format t "~%SURVIVED~%")
