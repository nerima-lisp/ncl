(defun f (p) (let ((a nil)) (dolist (x '(1 2 3)) (if (eql x p) (return x)) (if (eql x 7) 3 (funcall #'(lambda () (setf a x))))) a)) (print (f 9)) (print (f 2)) (format t "~%SURVIVED~%")
