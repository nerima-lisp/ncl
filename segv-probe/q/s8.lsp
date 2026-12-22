(defun f () (let ((a nil)) (dotimes (l 3) (funcall #'(lambda () (setf a l)))) a)) (print (f)) (format t "~%SURVIVED~%")
