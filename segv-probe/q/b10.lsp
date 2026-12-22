(defun f () (let ((a nil)) (block b (dolist (x '(1 2)) (funcall #'(lambda () (setf a t) (return-from b nil))))) a)) (print (f))
(format t "~%SURVIVED~%")
