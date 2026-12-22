(defun f (p) (let ((a 1)) (if p 3 (unwind-protect (setq a 2) (print a))) a)) (print (f nil)) (print (f t))
(format t "~%SURVIVED~%")
