(defun f () (let ((a nil)) (do ((l 3 (- l 1))) ((eql l 0)) (funcall #'(lambda () (setf a l)))) a)) (print (f)) (format t "~%SURVIVED~%")
