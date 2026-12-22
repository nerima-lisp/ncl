(defun f () (let ((a (list 1))) (dolist (x '(1 2)) (unwind-protect (funcall #'(lambda () (setq a x))) 0)) a)) (print (f)) (format t "~%SURVIVED~%")
