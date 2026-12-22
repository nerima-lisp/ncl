(defun g () (throw 'x nil)) (defun f () (let ((a 1)) (catch 'x (setq a 2) (g) (setq a 3)) a)) (print (f))
(format t "~%SURVIVED~%")
