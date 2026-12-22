(defun f () (let ((a 1)) (dolist (x '(1 2)) (unwind-protect (setq a x) (print a))) a)) (print (f))
(format t "~%SURVIVED~%")
