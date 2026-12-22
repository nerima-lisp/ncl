(defun f () (let ((a 1)) (block b (setq a 2) (funcall #'(lambda () (return-from b nil))) (setq a 3)) a)) (print (f)) (format t "~%SURVIVED~%")
