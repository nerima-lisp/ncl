(defun f (p) (let ((a nil)) (block b (if p 3 (funcall #'(lambda () (setf a t) (return-from b nil))))) a)) (print (f nil))
(format t "~%SURVIVED~%")
