(defun f (p) (let ((a nil)) (block b (if p (return-from b 1)) (if (car (list p)) (setq a 1) (funcall #'(lambda () (setf a 2))))) a)) (print (f nil)) (print (f t)) (format t "~%SURVIVED~%")
