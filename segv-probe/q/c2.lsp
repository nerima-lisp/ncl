(defun f () (let ((a 1)) (catch 'x (setq a 2) (throw 'x nil)) a)) (print (f))
(format t "~%SURVIVED~%")
