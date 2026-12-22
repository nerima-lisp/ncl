(defun f (p) (let ((a 1)) (block b (if p (setq a 2) (setq a 4)) (funcall #'(lambda () (return-from b nil))) (setq a 3)) a)) (print (f t)) (print (f nil)) (format t "~%SURVIVED~%")
