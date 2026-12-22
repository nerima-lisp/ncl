(defun f () (let ((a nil)) (dolist (x '(1 2)) (funcall #'(lambda () (setf a x)))) a)) (print (f)) (format t "~%SURVIVED~%")
