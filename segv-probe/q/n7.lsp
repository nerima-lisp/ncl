(defun f () (let ((a (list 1))) (dolist (x '(1 2)) (unwind-protect (funcall #'(lambda () (setq a x))) (print a))) a)) (print (f)) (format t "~%SURVIVED~%")
