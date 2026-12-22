(defun f () (let ((a nil)) (block b (tagbody (funcall #'(lambda () (setf a t) (return-from b nil))))) a)) (print (f))
(format t "~%SURVIVED~%")
