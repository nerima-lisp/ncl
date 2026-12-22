(defun f (p) (let ((a 1)) (catch 'x (if p (progn (setq a 2) (throw 'x nil)) 3)) a)) (print (f nil)) (print (f t))
(format t "~%SURVIVED~%")
