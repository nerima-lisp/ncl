(defun f (p) (let ((a 1)) (if p (unwind-protect (setq a 2) (print a)) 3) a)) (print (f nil)) (print (f t))
(format t "~%SURVIVED~%")
